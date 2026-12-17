use super::{wire::MapGlance, ProfileMemo};
use zephium_map::{
    destinations::DestinationId, glance::Glance, robots::Robots, session::DestinationCache,
};

fn key(id: &DestinationId) -> Option<[u8; 8]> {
    Some(u64::from_str_radix(id.as_str(), 16).ok()?.to_be_bytes())
}

impl DestinationCache for ProfileMemo {
    fn robots(&self, origin: &str) -> Option<(u64, Robots)> {
        let (at, bytes) =
            self.while_current(|| self.store.map_robots(self.profile, origin.to_owned()))??;
        let rules = match bytes.strip_prefix(b"v2\n") {
            Some(body) => serde_json::from_slice(body).ok()?,
            None => Robots::from_sample(&bytes, false),
        };
        Some((at.try_into().ok()?, rules))
    }

    fn remember_robots(&self, origin: &str, _: u64, rules: &Robots) {
        let mut bytes = b"v2\n".to_vec();
        if serde_json::to_writer(&mut bytes, rules).is_ok()
            && bytes.len() <= 65536
            && !bytes.windows(3).any(|w| w == b"://")
        {
            self.while_current(|| {
                self.store
                    .save_map_robots(self.profile, origin.to_owned(), bytes)
            });
        }
    }

    fn glance(&self, id: &DestinationId) -> Option<(u64, Glance)> {
        let key = key(id)?;
        let row = self.while_current(|| self.store.map_glance(self.profile, key))??;
        let at = row.at.try_into().ok()?;
        let wire: MapGlance = serde_json::from_slice(&row.glance).ok()?;
        Some((at, wire.cached(at)?))
    }

    fn remember_glance(&self, id: &DestinationId, _: u64, glance: &Glance) {
        if let (Some(key), Ok(bytes)) = (key(id), serde_json::to_vec(&MapGlance::from(glance))) {
            self.while_current(|| self.store.queue_map_glance(self.profile, key, bytes));
        }
    }
}
