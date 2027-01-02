//! [`Client`]'s side of the rules by place and by closeness
//! (`friend_map::gates`).

use super::*;
use fm::gates::{Instead, PersonRules, PersonRulesView, Spot, TripAsk};

impl Client {
    /// Mark someone as a close friend, or no longer. They aren't told.
    pub async fn map_close(&self, friend: &Aci, on: bool) {
        let outs = self.inner.map.map.lock().unwrap().set_close(friend, on, now_ms());
        self.map_rules_done(outs).await;
    }

    /// Protect a spot, change how, or stop (`show` None).
    pub async fn map_area(&self, spot: &Spot, radius_m: Option<u32>, show: Option<Instead>) -> CResult<()> {
        let outs = self.inner.map.map.lock().unwrap().set_area(spot, radius_m, show, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?;
        self.map_rules_done(outs).await;
        Ok(())
    }

    /// What people who aren't close get while we aren't in the same city.
    pub async fn map_city(&self, show: Option<Instead>) {
        let outs = self.inner.map.map.lock().unwrap().set_city(show, now_ms());
        self.map_rules_done(outs).await;
    }

    async fn map_rules_done(&self, outs: Vec<Out>) {
        self.map_run(outs).await;
        self.map_save_soon();
    }

    /// Someone's rules in their share editor, for the choices made there so
    /// far. Nothing is kept or sent.
    pub fn map_person_rules(&self, friend: &Aci, share: &Share, chosen: Option<PersonRules>) -> PersonRulesView {
        self.inner.map.map.lock().unwrap().person_rules(friend, share, chosen, now_ms())
    }

    /// What to ask before a trip that our rules would hide part of.
    pub fn map_trip_ask(&self, dest: &fm::trip::TripDest, to: &BTreeSet<Aci>) -> Option<TripAsk> {
        let e = self.inner.engine.lock().unwrap();
        self.inner.map.map.lock().unwrap().trip_ask(dest, to, now_ms(), &|a| e.display_name(a, None))
    }
}
