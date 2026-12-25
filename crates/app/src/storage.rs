//! Where saves, models and settings are kept: files natively, the browser's
//! database on the web. Nothing waits here, as a browser cannot: ask, and the
//! answer is among the [`Reply`]s of some later frame.

use std::cell::RefCell;
use std::rc::Rc;

pub enum Reply {
    /// The names there are, in order
    Listed(Vec<String>),
    Loaded {
        name: String,
        bytes: Vec<u8>,
    },
    Saved {
        name: String,
    },
    /// A file the player picked from their computer
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Picked {
        name: String,
        bytes: Vec<u8>,
    },
    /// A sentence for the player
    Failed(String),
}

/// What the files of models end in.
pub const MODEL_ENDING: &str = ".ron";

/// The name of a model, from the name of its file.
pub fn model_name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file).trim_end_matches(MODEL_ENDING)
}

pub fn model_file(name: &str) -> String {
    format!("models/{name}{MODEL_ENDING}")
}

#[derive(Clone, Default)]
pub struct Storage {
    replies: Rc<RefCell<Vec<Reply>>>,
}

/// Names look like `saves/My town` and become file names, so only what is safe
/// in one is kept.
pub fn clean(name: &str) -> String {
    let good = |c: char| c.is_alphanumeric() || " -_.".contains(c);
    let name: String = name.chars().filter(|c| good(*c)).take(60).collect();
    name.trim().trim_start_matches('.').to_string()
}

impl Storage {
    pub fn replies(&self) -> Vec<Reply> {
        std::mem::take(&mut self.replies.borrow_mut())
    }

    fn reply(&self, r: Reply) {
        self.replies.borrow_mut().push(r);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::{fs, io};

    fn folder() -> PathBuf {
        let base = std::env::var_os("BUSINESS_GAME_DATA").map(PathBuf::from);
        base.or_else(|| dirs::data_dir().map(|d| d.join("Business Game"))).unwrap_or_else(|| "data".into())
    }

    fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // Beside it first and then over it, so that a crash or a full disk
        // never costs the old one
        let half = path.with_extension("part");
        fs::write(&half, bytes)?;
        fs::rename(&half, path)
    }

    impl Storage {
        pub fn save(&self, name: &str, bytes: Vec<u8>) {
            self.reply(match write(&folder().join(name), &bytes) {
                Ok(()) => Reply::Saved { name: name.into() },
                Err(e) => Reply::Failed(format!("Could not save: {e}")),
            });
        }

        /// Says nothing when there is no such file.
        pub fn load(&self, name: &str) {
            match fs::read(folder().join(name)) {
                Ok(bytes) => self.reply(Reply::Loaded { name: name.into(), bytes }),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => self.reply(Reply::Failed(format!("Could not load: {e}"))),
            }
        }

        pub fn list(&self) {
            let mut names = Vec::new();
            for kind in ["saves", "models"] {
                let files = fs::read_dir(folder().join(kind)).into_iter().flatten().flatten();
                let files = files.filter_map(|f| f.file_name().into_string().ok());
                names.extend(
                    files.filter(|f| !f.ends_with(".part") && !f.starts_with('.')).map(|f| format!("{kind}/{f}")),
                );
            }
            names.sort();
            self.reply(Reply::Listed(names));
        }

        pub fn remove(&self, name: &str) {
            if let Err(e) = fs::remove_file(folder().join(name)) {
                self.reply(Reply::Failed(format!("Could not delete: {e}")));
            }
            self.list();
        }

        /// Whether the game was started from its source, whose own models can
        /// then be written to.
        pub fn has_source() -> bool {
            Path::new(content::MODELS_FOLDER).is_dir()
        }

        /// Among the models that come with the game. Answered as `content/` and
        /// the name.
        pub fn save_in_source(&self, name: &str, bytes: &[u8]) {
            self.reply(match write(&Path::new(content::MODELS_FOLDER).join(name), bytes) {
                Ok(()) => Reply::Saved { name: format!("content/{name}") },
                Err(e) => Reply::Failed(format!("Could not save: {e}")),
            });
        }

        /// Where the files are, to show the player.
        pub fn place() -> String {
            folder().display().to_string()
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use js_sys::{Array, Reflect, Uint8Array};
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
const open = () => new Promise((ok, no) => {
  const r = indexedDB.open("business_game", 1);
  r.onupgradeneeded = () => r.result.createObjectStore("files");
  r.onsuccess = () => ok(r.result);
  r.onerror = () => no(r.error);
});
const run = async (mode, ask) => {
  const db = await open();
  try {
    return await new Promise((ok, no) => {
      const t = db.transaction("files", mode);
      const r = ask(t.objectStore("files"));
      t.oncomplete = () => ok(r.result);
      t.onerror = t.onabort = () => no(t.error);
    });
  } finally { db.close(); }
};
export const put = (name, bytes) => run("readwrite", s => s.put(bytes, name));
export const get = name => run("readonly", s => s.get(name));
export const list = () => run("readonly", s => s.getAllKeys());
export const forget = name => run("readwrite", s => s.delete(name));
export function download(name, bytes) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([bytes]));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
}
export const pick = () => new Promise(ok => {
  const i = document.createElement("input");
  i.type = "file";
  i.oncancel = () => ok(undefined);
  i.onchange = async () => {
    const f = i.files[0];
    ok(f && { name: f.name, bytes: new Uint8Array(await f.arrayBuffer()) });
  };
  i.click();
});
"#)]
    extern "C" {
        #[wasm_bindgen(catch)]
        async fn put(name: &str, bytes: Uint8Array) -> Result<JsValue, JsValue>;
        #[wasm_bindgen(catch)]
        async fn get(name: &str) -> Result<JsValue, JsValue>;
        #[wasm_bindgen(catch)]
        async fn list() -> Result<JsValue, JsValue>;
        #[wasm_bindgen(catch)]
        async fn forget(name: &str) -> Result<JsValue, JsValue>;
        #[wasm_bindgen(catch)]
        async fn pick() -> Result<JsValue, JsValue>;
        fn download(name: &str, bytes: Uint8Array);
    }

    fn why(what: &str, e: JsValue) -> Reply {
        let e = Reflect::get(&e, &"message".into()).ok().and_then(|m| m.as_string()).unwrap_or_default();
        Reply::Failed(format!("Could not {what}: {e}"))
    }

    impl Storage {
        pub fn has_source() -> bool {
            false
        }

        pub fn save_in_source(&self, _: &str, _: &[u8]) {}

        fn later(&self, work: impl Future<Output = Option<Reply>> + 'static) {
            let to = self.clone();
            wasm_bindgen_futures::spawn_local(async move {
                if let Some(r) = work.await {
                    to.reply(r);
                }
            });
        }

        pub fn save(&self, name: &str, bytes: Vec<u8>) {
            let name = name.to_string();
            self.later(async move {
                let done = put(&name, Uint8Array::from(&bytes[..])).await;
                Some(done.map_or_else(|e| why("save", e), |_| Reply::Saved { name }))
            });
        }

        /// Says nothing when there is no such file.
        pub fn load(&self, name: &str) {
            let name = name.to_string();
            self.later(async move {
                match get(&name).await {
                    Ok(v) if v.is_undefined() => None,
                    Ok(v) => Some(Reply::Loaded { name, bytes: Uint8Array::new(&v).to_vec() }),
                    Err(e) => Some(why("load", e)),
                }
            });
        }

        pub fn list(&self) {
            self.later(async {
                Some(match list().await {
                    Ok(names) => Reply::Listed(Array::from(&names).iter().filter_map(|n| n.as_string()).collect()),
                    Err(e) => why("list the saves", e),
                })
            });
        }

        pub fn remove(&self, name: &str) {
            let name = name.to_string();
            let to = self.clone();
            self.later(async move {
                let done = forget(&name).await;
                to.list();
                done.err().map(|e| why("delete", e))
            });
        }

        pub fn download(&self, name: &str, bytes: &[u8]) {
            download(name, Uint8Array::from(bytes));
        }

        pub fn pick(&self) {
            self.later(async {
                match pick().await {
                    Ok(v) if v.is_undefined() => None,
                    Ok(v) => {
                        let part = |key: &str| Reflect::get(&v, &key.into()).unwrap_or_default();
                        let name = part("name").as_string().unwrap_or_default();
                        Some(Reply::Picked { name, bytes: Uint8Array::new(&part("bytes")).to_vec() })
                    }
                    Err(e) => Some(why("read the file", e)),
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_their_folder() {
        assert_eq!(clean("../../etc/passwd"), "etcpasswd");
        assert_eq!(clean("  My town 2.1 "), "My town 2.1");
        assert_eq!(clean("a\\b:c\0"), "abc");
    }
}
