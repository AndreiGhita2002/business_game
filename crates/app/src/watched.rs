use content::Materials;
use web_time::Instant;

/// The materials file, looked at again whenever it is written, when the game
/// was started from its source.
#[derive(Default)]
pub struct Watched {
    seen: Option<std::time::SystemTime>,
    looked: Option<Instant>,
}

impl Watched {
    /// The new ones, right after they were written. `now` are those in use.
    pub fn materials(&mut self, now: &Materials) -> Option<Result<Materials, String>> {
        if self.looked.is_some_and(|l| l.elapsed().as_secs_f32() < 0.5) {
            return None;
        }
        self.looked = Some(Instant::now());
        let written = std::fs::metadata(content::MATERIALS_FILE).and_then(|m| m.modified()).ok()?;
        let new = self.seen.is_some_and(|s| s != written);
        self.seen = Some(written);
        let text = new.then(|| std::fs::read_to_string(content::MATERIALS_FILE).ok()).flatten()?;
        Some(match Materials::read(&text) {
            Ok(m) if m.follows(now) => Ok(m),
            Ok(_) => Err("materials were removed or moved about: start the game again to see that".into()),
            Err(e) => Err(e.to_string()),
        })
    }
}
