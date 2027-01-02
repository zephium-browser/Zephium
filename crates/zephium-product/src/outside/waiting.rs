use super::*;

/// A durable, text-only start. It never inherits a grant, executable or a
/// previous answer to a permission request.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Waiting {
    pub after: Session,
    pub words: String,
}

impl Sessions {
    pub async fn start_after(
        &mut self,
        after: Session,
        scope: Scope,
        provider: agent::Provider,
        place: Place,
        words: String,
    ) -> Result<Session, Error> {
        if !safe(&words, 16384)
            || words.contains("://")
            || self.id(after).is_err()
            || scope.profile != after.scope.profile
            || (place == Place::OwnCopy && self.product.shelf.is_none())
            || agent::kind(&provider).is_none()
        {
            return Err(Error::Invalid);
        }
        let key = self
            .product
            .on_worker(move |w| {
                let folder = w
                    .session(after)?
                    .conversation
                    .folder
                    .clone()
                    .ok_or(Error::Invalid)?;
                w.input(scope, words.clone(), (&[], &[]), None)?;
                let key = w.open_session(scope, named(&words), vec![], provider, None, None)?;
                w.apply(
                    scope,
                    w.store.current_revision()?,
                    Intent::SetRun {
                        run: key.run,
                        state: TaskState::Waiting,
                        result: None,
                    },
                )?;
                let record = w.records.sessions.get_mut(&key.run).ok_or(Error::Missing)?;
                record.step("Waiting for the other session");
                let c = &mut record.conversation;
                c.folder = Some(folder);
                c.place = place;
                c.waiting = Some(Waiting { after, words });
                Ok(key)
            })
            .await?;
        self.check_waiting = true;
        Ok(key)
    }

    pub async fn cancel_waiting(&mut self, key: Session) -> Result<(), Error> {
        self.product
            .on_worker(move |w| {
                w.session(key)?;
                let c = &mut w
                    .records
                    .sessions
                    .get_mut(&key.run)
                    .ok_or(Error::Missing)?
                    .conversation;
                c.waiting.take().ok_or(Error::Missing)?;
                Ok(())
            })
            .await?;
        self.product
            .status(key, TaskState::Cancelled, "Cancelled before starting")
            .await
    }

    pub(super) async fn wake_waiting(&mut self) -> Result<(), Error> {
        self.check_waiting = false;
        if self.live.len() >= agent::bounds::LIVE {
            return Ok(());
        }
        let active: Vec<_> = self
            .live
            .values()
            .filter(|l| {
                l.turns_due != 0
                    || l.paused
                    || !l.queue.is_empty()
                    || !l.pending.is_empty()
                    || l.turn.is_some()
            })
            .map(|l| l.key)
            .collect();
        let next = self
            .product
            .on_worker(move |w| {
                for record in w.records.sessions.values() {
                    let c = &record.conversation;
                    let Some(wait) = &c.waiting else { continue };
                    if active.contains(&wait.after)
                        || c.archived
                        || w.session(record.session).is_err()
                        || !matches!(w.read(record.session.scope, Query::Task(record.session.run)), Ok(View::Task(task)) if !task.state.closed())
                        || record.client.is_some()
                        || !safe(&wait.words, 16384)
                        || wait.words.contains("://")
                        || agent::kind(&record.provider).is_none()
                    {
                        continue;
                    }
                    let Some(folder) = &c.folder else { continue };
                    if active.iter().any(|k| {
                        w.session(*k)
                            .is_ok_and(|r| r.conversation.folder.as_ref() == Some(folder))
                    }) {
                        continue;
                    }
                    return Ok(Some((
                        record.session,
                        record.provider.clone(),
                        folder.clone(),
                        c.place,
                        wait.words.clone(),
                    )));
                }
                Ok(None)
            })
            .await?;
        let Some((key, provider, folder, place, words)) = next else {
            return Ok(());
        };
        let spec = agent::StartSpec {
            id: session_id(&key.run.to_string())?,
            provider,
            folder,
            place,
            copy_of: None,
            launch: agent::Launch::New { prompt: None },
            model: None,
            effort: None,
            mode: agent::ModeId("ask".into()),
            mcp: None,
            own_setup: false,
            attachments_dir: Default::default(),
            #[cfg(target_os = "macos")]
            group_record: None,
        };
        let initial = Message {
            words,
            ..Default::default()
        };
        if self
            .begin(
                key.scope,
                spec,
                initial,
                false,
                None,
                (true, None, Some(key)),
            )
            .await
            .is_err()
        {
            self.product
                .on_worker(move |w| {
                    let c = &mut w
                        .records
                        .sessions
                        .get_mut(&key.run)
                        .ok_or(Error::Missing)?
                        .conversation;
                    if let Some(wait) = c.waiting.take() {
                        c.unsent.push(wait.words)
                    }
                    Ok(())
                })
                .await?;
            self.product
                .status(
                    key,
                    TaskState::Cancelled,
                    "Could not start the waiting session",
                )
                .await?;
        }
        self.check_waiting = true;
        Ok(())
    }
}
