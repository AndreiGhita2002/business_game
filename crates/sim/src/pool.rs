use std::fmt;
use std::marker::PhantomData;

use serde::{Deserialize, Deserializer, Serialize};

/// Names an object in a [`Pool`]. Stops working, rather than naming something
/// else, once the object is gone.
#[derive(Serialize, Deserialize)]
#[serde(bound = "")]
pub struct Handle<T> {
    pub index: u32,
    pub generation: u32,
    #[serde(skip)]
    of: PhantomData<fn() -> T>,
}

impl<T> Handle<T> {
    fn new(index: u32, generation: u32) -> Handle<T> {
        Handle { index, generation, of: PhantomData }
    }
}
// Written out, as deriving these would ask the same of T
impl<T> Clone for Handle<T> {
    fn clone(&self) -> Handle<T> {
        *self
    }
}
impl<T> Copy for Handle<T> {}
impl<T> Default for Handle<T> {
    /// Names nothing: generations start at 1.
    fn default() -> Handle<T> {
        Handle::new(0, 0)
    }
}
impl<T> PartialEq for Handle<T> {
    fn eq(&self, o: &Handle<T>) -> bool {
        (self.index, self.generation) == (o.index, o.generation)
    }
}
impl<T> Eq for Handle<T> {}
impl<T> PartialOrd for Handle<T> {
    fn partial_cmp(&self, o: &Handle<T>) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl<T> Ord for Handle<T> {
    fn cmp(&self, o: &Handle<T>) -> std::cmp::Ordering {
        (self.index, self.generation).cmp(&(o.index, o.generation))
    }
}
impl<T> std::hash::Hash for Handle<T> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (self.index, self.generation).hash(h);
    }
}
impl<T> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{}.{}", self.index, self.generation)
    }
}

/// Objects in slots, walked in slot order and reused last freed first, so two
/// machines that did the same things agree on where everything is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pool<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

impl<T> Default for Pool<T> {
    fn default() -> Pool<T> {
        Pool { slots: Vec::new(), free: Vec::new() }
    }
}

impl<T> Pool<T> {
    pub fn insert(&mut self, value: T) -> Handle<T> {
        let index = self.free.pop().unwrap_or_else(|| {
            self.slots.push(Slot { generation: 0, value: None });
            (self.slots.len() - 1) as u32
        });
        let slot = &mut self.slots[index as usize];
        slot.generation = slot.generation.wrapping_add(1);
        slot.value = Some(value);
        Handle::new(index, slot.generation)
    }

    pub fn remove(&mut self, id: Handle<T>) -> Option<T> {
        let slot = self.slots.get_mut(id.index as usize).filter(|s| s.generation == id.generation)?;
        let value = slot.value.take()?;
        self.free.push(id.index);
        Some(value)
    }

    pub fn get(&self, id: Handle<T>) -> Option<&T> {
        self.slots.get(id.index as usize).filter(|s| s.generation == id.generation)?.value.as_ref()
    }

    pub fn get_mut(&mut self, id: Handle<T>) -> Option<&mut T> {
        self.slots.get_mut(id.index as usize).filter(|s| s.generation == id.generation)?.value.as_mut()
    }

    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = (Handle<T>, &T)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.value.as_ref().map(|v| (Handle::new(i as u32, s.generation), v)))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Handle<T>, &mut T)> {
        self.slots.iter_mut().enumerate().filter_map(|(i, s)| {
            let generation = s.generation;
            s.value.as_mut().map(|v| (Handle::new(i as u32, generation), v))
        })
    }
}

/// Reading checks that the free list names every empty slot exactly once, as a
/// damaged one would later hand the same slot out twice.
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Pool<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Pool<T>, D::Error> {
        #[derive(Deserialize)]
        struct Raw<T> {
            slots: Vec<Slot<T>>,
            free: Vec<u32>,
        }
        let raw = Raw::<T>::deserialize(d)?;
        let mut empty: Vec<bool> = raw.slots.iter().map(|s| s.value.is_none()).collect();
        for i in &raw.free {
            match empty.get_mut(*i as usize) {
                Some(e) if *e => *e = false,
                _ => return Err(serde::de::Error::custom("a pool's free list is damaged")),
            }
        }
        if empty.contains(&true) {
            return Err(serde::de::Error::custom("a pool has a slot nobody can use"));
        }
        Ok(Pool { slots: raw.slots, free: raw.free })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_handle_is_refused_once_its_slot_is_reused() {
        let mut pool = Pool::default();
        assert_eq!(pool.get(Handle::default()), None);
        let a = pool.insert("a");
        assert_eq!(pool.remove(a), Some("a"));
        assert_eq!(pool.remove(a), None);
        let b = pool.insert("b");
        assert_eq!(a.index, b.index);
        assert_eq!((pool.get(a), pool.get(b), pool.len()), (None, Some(&"b"), 1));
    }

    #[test]
    fn walks_in_slot_order() {
        let mut pool = Pool::default();
        let ids: Vec<_> = (0..5).map(|i| pool.insert(i)).collect();
        pool.remove(ids[1]);
        pool.remove(ids[3]);
        pool.insert(9);
        assert_eq!(pool.iter().map(|(_, v)| *v).collect::<Vec<_>>(), [0, 2, 9, 4]);
    }

    #[test]
    fn a_damaged_free_list_is_refused() {
        let mut pool = Pool::default();
        let ids: Vec<_> = (0..3).map(|i: u32| pool.insert(i)).collect();
        pool.remove(ids[1]);
        let bytes = |p: &Pool<u32>| postcard::to_allocvec(p).unwrap();
        let read = |b: &[u8]| postcard::from_bytes::<Pool<u32>>(b);
        assert_eq!(read(&bytes(&pool)).unwrap(), pool);
        for free in [vec![], vec![0], vec![1, 1], vec![7]] {
            let broken = Pool { free, ..pool.clone() };
            assert!(read(&bytes(&broken)).is_err());
        }
    }
}
