//! What is known of every coding agent on this computer between two starts of
//! the window: its models, and how the last one of it was set.

use zephium_core::preferences::{Preference as P, PreferenceValue as V};
use zephium_host::cards::outside::kept::{self, Kept};

use super::*;

/// Whether a program was asked what it can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asked {
    Now,
    Told,
    /// It did not say. It may be asked again.
    Silent,
}

impl Working {
    fn as_kept(&self) -> String {
        let mut all: Vec<Kept> = vec![];
        let who = self.set.iter().map(|(who, _)| who);
        for who in who.chain(self.ways.iter().map(|(who, _)| who)) {
            if all.iter().all(|k| k.who != *who) {
                all.push(Kept {
                    who: who.clone(),
                    set: self.set(who),
                    ways: self.ways(who),
                });
            }
        }
        kept::written(&all)
    }

    /// As if these were here, and nothing was known of them yet.
    #[cfg(test)]
    pub(in crate::shell) fn forgets(&mut self, all: &[protocol::Provider]) {
        self.installed = all.to_vec();
        (self.ways, self.set) = (vec![], vec![]);
        self.able = all.iter().map(|who| (who.clone(), Asked::Now)).collect();
    }

    pub(super) fn asked(&self, who: &protocol::Provider) -> Option<Asked> {
        let known = self.able.iter().find(|(of, _)| of == who);
        known.map(|(_, asked)| *asked)
    }

    fn asks(&mut self, who: &protocol::Provider, now: Asked) {
        self.able.retain(|(of, _)| of != who);
        self.able.push((who.clone(), now));
    }

    /// Takes what a program said it can do. A model that is gone is not
    /// chosen any more.
    pub(in crate::shell) fn can_now(&mut self, who: &protocol::Provider, told: protocol::Able) {
        let has = |id: &String| told.can.models.iter().any(|m| m.id == *id);
        let mut set = self.set(who);
        if set.model.as_ref().is_some_and(|id| !has(id)) {
            set.model = None;
            self.set.retain(|(of, _)| of != who);
            self.set.push((who.clone(), set));
        }
        let ways = Ways {
            can: told.can,
            model: told.model,
        };
        self.ways.retain(|(of, _)| of != who);
        self.ways.push((who.clone(), ways));
    }
}

impl Shell {
    /// Takes it as it is kept, at the start and where another window changed
    /// it.
    pub(in crate::shell) fn read_coders(&mut self) {
        let V::Text(kept) = self.store.state.settings.value.value(P::Coders) else {
            return;
        };
        let all = kept::read(&kept);
        let working = &mut self.working;
        working.set = all.iter().map(|k| (k.who.clone(), k.set.clone())).collect();
        working.ways = all.into_iter().map(|k| (k.who, k.ways)).collect();
    }

    pub(super) fn keep_coders(&mut self, cx: &mut Context<Self>) {
        let kept = V::Text(self.working.as_kept());
        if self.store.state.settings.value.value(P::Coders) != kept {
            self.set(P::Coders, kept, cx);
        }
    }

    /// Asks those on this computer which models they have, once while it
    /// runs and `first` before the others. Nothing is said to any of them.
    pub(super) fn ask_able(&mut self, first: &protocol::Provider, cx: &mut Context<Self>) {
        if self.connected.outside.is_none() {
            return;
        }
        let says = |who: &protocol::Provider| !matches!(who, protocol::Provider::Acp { .. });
        let others = self.working.installed.iter().filter(|who| *who != first);
        let all = std::iter::once(first).chain(others);
        let all = all.filter(|who| says(who)).cloned();
        let new = |who: &protocol::Provider| {
            !matches!(self.working.asked(who), Some(Asked::Now | Asked::Told))
        };
        let all: Vec<_> = all.filter(new).collect();
        if all.is_empty() {
            return;
        }
        for who in &all {
            self.working.asks(who, Asked::Now);
        }
        cx.spawn(async move |this, cx| {
            for who in all {
                let told = protocol::able(&Default::default(), &who).await;
                let _ = this.update(cx, |s, cx| {
                    let now = match told {
                        Ok(told) => {
                            s.working.can_now(&who, told);
                            s.keep_coders(cx);
                            Asked::Told
                        }
                        Err(_) => Asked::Silent,
                    };
                    s.working.asks(&who, now);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Able, Capabilities, ConfigChange, ModeId, ModelChoice, Provider};

    #[test]
    fn it_is_known_again_after_a_start() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            let who = Provider::Claude;
            let has = |ids: &[&str]| Able {
                can: Capabilities {
                    models: ids
                        .iter()
                        .map(|id| ModelChoice {
                            id: (*id).into(),
                            label: (*id).into(),
                            about: String::new(),
                            efforts: vec![],
                        })
                        .collect(),
                    ..Default::default()
                },
                model: None,
            };
            b.update(|s, _, cx| {
                s.working.can_now(&who, has(&["one", "two"]));
                (s.working).keep_set(&who, &ConfigChange::Model("two".into()));
                (s.working).keep_set(&who, &ConfigChange::Mode(ModeId("ask".into())));
                s.keep_coders(cx);
            })?;
            let kept = |s: &Shell| s.store.state.settings.value.value(P::Coders);
            b.settle(|_| true, move |s| kept(s) != V::Text(String::new()))?;
            b.update(|s, _, _| {
                s.working.set.clear();
                s.working.ways.clear();
                s.read_coders();
                assert_eq!(s.working.ways(&who).can.models.len(), 2);
                let set = s.working.set(&who);
                assert_eq!(set.model.as_deref(), Some("two"));
                assert_eq!(set.mode, Some(ModeId("ask".into())));
                // One that is gone is not started with.
                s.working.can_now(&who, has(&["one"]));
                let set = s.working.set(&who);
                assert_eq!((set.model, set.mode), (None, Some(ModeId("ask".into()))));
            })?;
            Ok(())
        })
    }
}
