use super::*;

impl Downloads {
    pub(crate) fn call(
        self: &Rc<Self>,
        partition: Partition,
        call: DownloadCall,
        done: DownloadCompletion,
    ) {
        if self.stopping.get()
            || self.retired.borrow().contains(&partition.profile())
            || !call.validate()
        {
            done.finish(DownloadResponse::Error {
                error: DownloadError::Unavailable,
            });
            return;
        }
        self.ensure_recovery(partition);
        if let DownloadCall::Restart { id } = &call {
            let url = self
                .retries
                .borrow()
                .iter()
                .find(|(owner, key, _)| *owner == partition && key.to_string() == *id)
                .map(|(_, _, url)| url.clone());
            if let Some(url) = url {
                done.finish(DownloadResponse::Restart(url));
                return;
            }
            if volatile_history(partition) {
                done.finish(DownloadResponse::Error {
                    error: DownloadError::Source,
                });
                return;
            }
        }
        if matches!(call, DownloadCall::RetryCleanup) {
            self.schedule_recovery(partition.profile());
            done.finish(DownloadResponse::Accepted);
            return;
        }
        if matches!(call, DownloadCall::Updates) {
            let mut records: Vec<_> = self
                .recent
                .borrow()
                .iter()
                .filter(|(owner, _)| owner.profile() == partition.profile())
                .map(|(_, record)| record.view())
                .collect();
            records.extend(
                self.active
                    .borrow()
                    .values()
                    // The save acknowledgement decides whether the address fit.
                    .filter(|transfer| {
                        transfer.partition.profile() == partition.profile()
                            && transfer.record.state != DownloadState::PausedRestart
                    })
                    .map(|transfer| transfer.record.view()),
            );
            let removed = self
                .forgotten
                .borrow()
                .iter()
                .filter(|(owner, _)| *owner == partition.profile())
                .map(|(_, id)| id.to_string())
                .collect();
            done.finish(DownloadResponse::Updates {
                entries: records,
                removed,
                cleanup: self.cleanup_status(partition.profile()),
            });
            return;
        }
        if self.calls.borrow().len() >= MAX_UI_CALLS {
            done.finish(DownloadResponse::Error {
                error: DownloadError::Capacity,
            });
            return;
        }
        if let DownloadCall::Cancel { id } = &call {
            let id = DownloadId::parse(id).expect("validated download id");
            let can_cancel = self.active.borrow().get(&id).is_some_and(|transfer| {
                transfer.partition.profile() == partition.profile()
                    && !transfer.record.state.terminal()
                    && transfer.record.state != DownloadState::Finalizing
            });
            if can_cancel {
                self.cancel(id, None);
                done.finish(DownloadResponse::Accepted);
            } else {
                done.finish(DownloadResponse::Error {
                    error: DownloadError::Invalid,
                });
            }
            return;
        }
        if let DownloadCall::Keep { id } | DownloadCall::Discard { id } = &call {
            let id = DownloadId::parse(id).expect("validated download id");
            let result = if matches!(call, DownloadCall::Keep { .. }) {
                self.keep(partition, id)
            } else {
                self.discard(partition, id)
            };
            done.finish(match result {
                Ok(()) => DownloadResponse::Accepted,
                Err(error) => DownloadResponse::Error { error },
            });
            return;
        }
        if let DownloadCall::Pause { id } = &call {
            let id = DownloadId::parse(id).expect("validated download id");
            let result = self.user_pause(partition, id);
            done.finish(match result {
                Ok(()) => DownloadResponse::Accepted,
                Err(error) => DownloadResponse::Error { error },
            });
            return;
        }
        if let DownloadCall::Resume { id } = &call {
            let id = DownloadId::parse(id).expect("validated download id");
            let result = self.resume(partition, id);
            done.finish(match result {
                Ok(()) => DownloadResponse::Accepted,
                Err(error) => DownloadResponse::Error { error },
            });
            return;
        }
        let token = self.next_call.get();
        let Some(next) = token.checked_add(1) else {
            done.finish(DownloadResponse::Error {
                error: DownloadError::Capacity,
            });
            return;
        };
        self.next_call.set(next);
        self.calls.borrow_mut().insert(
            token,
            UiCall {
                partition,
                call: call.clone(),
                done,
            },
        );
        self.ensure_timer();
        let private = matches!(partition, Partition::Ephemeral(_));
        match call {
            DownloadCall::Restart { id } => {
                let id = DownloadId::parse(&id).expect("validated download id");
                self.ui_store(token, partition, DownloadStoreCall::TakeRestart(id));
            }
            DownloadCall::List { before, limit } => {
                if volatile_history(partition) {
                    self.ui_reply(token, DownloadStoreReply::Page(Vec::new()));
                } else {
                    self.ui_store(
                        token,
                        partition,
                        DownloadStoreCall::List {
                            before: before.and_then(|id| DownloadId::parse(&id)),
                            limit,
                            session: self.session,
                            active: self
                                .active
                                .borrow()
                                .iter()
                                .filter(|(_, transfer)| {
                                    transfer.partition.profile() == partition.profile()
                                })
                                .map(|(id, _)| *id)
                                .collect(),
                        },
                    );
                }
            }
            DownloadCall::SetAskDestination { enabled } => {
                if let Some(request) = self.calls.borrow_mut().get_mut(&token) {
                    request.call = DownloadCall::Preferences;
                }
                if private {
                    let mut preferences = self
                        .preferences
                        .borrow()
                        .get(&partition.profile())
                        .cloned()
                        .unwrap_or_default();
                    preferences.ask_destination = enabled;
                    self.ui_reply(token, DownloadStoreReply::Preferences(preferences));
                } else {
                    self.ui_store(
                        token,
                        partition,
                        DownloadStoreCall::SetPreferences(
                            DownloadPreferenceChange::AskDestination(enabled),
                        ),
                    );
                }
            }
            DownloadCall::Preferences | DownloadCall::ChooseDirectory => {
                let cached = self.preferences.borrow().get(&partition.profile()).cloned();
                if private {
                    self.ui_reply(
                        token,
                        DownloadStoreReply::Preferences(cached.unwrap_or_default()),
                    );
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::Preferences);
                }
            }
            DownloadCall::Open { id }
            | DownloadCall::Reveal { id }
            | DownloadCall::Locate { id } => {
                let id = DownloadId::parse(&id).expect("validated download id");
                let recent = self
                    .recent
                    .borrow()
                    .iter()
                    .find(|(owner, record)| {
                        owner.profile() == partition.profile() && record.id == id
                    })
                    .map(|(_, record)| record.clone());
                if let Some(record) = recent {
                    self.ui_reply(token, DownloadStoreReply::Record(Some(Box::new(record))));
                } else if private {
                    self.ui_reply(token, DownloadStoreReply::Error(DownloadError::MissingFile));
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::Get(id));
                }
            }
            DownloadCall::Forget { id } => {
                let id = DownloadId::parse(&id).expect("validated download id");
                if self.active.borrow().contains_key(&id) {
                    self.ui_reply(token, DownloadStoreReply::Error(DownloadError::Invalid));
                } else if private {
                    self.ui_reply(token, DownloadStoreReply::Saved);
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::Forget(id));
                }
            }
            DownloadCall::Clear => {
                if private {
                    self.ui_reply(token, DownloadStoreReply::Saved);
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::Clear);
                }
            }
            DownloadCall::ClearSince { since } => {
                if private {
                    self.ui_reply(token, DownloadStoreReply::Saved);
                } else {
                    self.ui_store(token, partition, DownloadStoreCall::ClearSince(since));
                }
            }
            DownloadCall::Cancel { .. }
            | DownloadCall::Pause { .. }
            | DownloadCall::Resume { .. }
            | DownloadCall::Keep { .. }
            | DownloadCall::Discard { .. }
            | DownloadCall::Updates
            | DownloadCall::RetryCleanup => {
                unreachable!()
            }
        }
    }

    fn ui_store(&self, token: u64, partition: Partition, call: DownloadStoreCall) {
        self.work.set(self.work.get() + 1);
        let sender = self.sender.clone();
        if !self.store.download_call(
            partition.profile(),
            call,
            Box::new(move |reply| {
                let _ = sender.send(Message::Ui(token, reply));
            }),
        ) {
            let _ = self.sender.send(Message::Ui(
                token,
                DownloadStoreReply::Error(DownloadError::Storage),
            ));
        }
    }

    pub(super) fn ui_reply(self: &Rc<Self>, token: u64, reply: DownloadStoreReply) {
        let Some(request) = self.calls.borrow_mut().remove(&token) else {
            return;
        };
        let UiCall {
            partition,
            call,
            done,
        } = request;
        if let DownloadStoreReply::Error(error) = reply {
            done.finish(DownloadResponse::Error { error });
            return;
        }
        match (call, reply) {
            (DownloadCall::Restart { id }, DownloadStoreReply::Record(Some(record))) => {
                if record.id.to_string() == id
                    && record.can_restart()
                    && let Some(url) = record.restart
                {
                    self.forgot(partition, record.id);
                    done.finish(DownloadResponse::Restart(url));
                } else {
                    done.finish(DownloadResponse::Error {
                        error: DownloadError::Source,
                    });
                }
            }
            (DownloadCall::List { before, limit }, DownloadStoreReply::Page(mut records)) => {
                let full = records.len() == limit as usize;
                for (owner, record) in self.recent.borrow().iter() {
                    if owner.profile() == partition.profile() {
                        records.retain(|old| old.id != record.id);
                        records.push(record.clone());
                    }
                }
                for transfer in self.active.borrow().values().filter(|transfer| {
                    transfer.partition.profile() == partition.profile()
                        && transfer.record.state != DownloadState::PausedRestart
                }) {
                    records.retain(|record| record.id != transfer.record.id);
                    records.push(transfer.record.clone());
                }
                records.retain(|record| {
                    before
                        .as_ref()
                        .is_none_or(|before| record.id.to_string() < *before)
                });
                records.sort_by_key(|record| std::cmp::Reverse(record.id));
                let more = full || records.len() > limit as usize;
                records.truncate(limit as usize);
                let next = if more {
                    records.last().map(|record| record.id.to_string())
                } else {
                    None
                };
                done.finish(DownloadResponse::Page {
                    entries: records.iter().map(DownloadRecord::view).collect(),
                    next,
                    supported: true,
                    cleanup: self.cleanup_status(partition.profile()),
                });
            }
            (DownloadCall::Preferences, DownloadStoreReply::Preferences(preferences)) => {
                self.preferences
                    .borrow_mut()
                    .insert(partition.profile(), preferences.clone());
                done.finish(DownloadResponse::Preferences {
                    site_downloads_require_confirmation: false,
                    preferences,
                    supported: true,
                });
            }
            (DownloadCall::ChooseDirectory, DownloadStoreReply::Preferences(preferences)) => {
                self.choose_directory(token, partition, preferences, done)
            }
            (
                call @ (DownloadCall::Open { .. }
                | DownloadCall::Reveal { .. }
                | DownloadCall::Locate { .. }),
                DownloadStoreReply::Record(Some(record)),
            ) => {
                if record.state != DownloadState::Completed {
                    done.finish(DownloadResponse::Error {
                        error: DownloadError::Invalid,
                    });
                    return;
                }
                let (Some(path), Some(identity)) = (record.destination, record.identity) else {
                    done.finish(DownloadResponse::Error {
                        error: DownloadError::MissingFile,
                    });
                    return;
                };
                #[cfg(target_os = "windows")]
                let reveal = !matches!(call, DownloadCall::Open { .. });
                #[cfg(target_os = "windows")]
                let source = record.source;
                self.calls.borrow_mut().insert(
                    token,
                    UiCall {
                        partition,
                        call,
                        done,
                    },
                );
                self.work.set(self.work.get() + 1);
                let sender = self.sender.clone();
                if std::thread::Builder::new()
                    .name("zephium-download-file-check".into())
                    .spawn(move || {
                        #[cfg(target_os = "macos")]
                        let result = verify_file(&path, &identity);
                        #[cfg(target_os = "windows")]
                        let result = if reveal {
                            super::super::download_files::verify_reveal(&path, &identity)
                        } else {
                            super::super::download_files::prepare_open(&path, &identity, &source)
                        };
                        let _ = sender.send(Message::Verified(token, path, result));
                    })
                    .is_err()
                {
                    self.work.set(self.work.get() - 1);
                    self.ui_reply(token, DownloadStoreReply::Error(DownloadError::Unavailable));
                }
            }
            (DownloadCall::Forget { id }, DownloadStoreReply::Saved) => {
                if let Some(id) = DownloadId::parse(&id) {
                    self.forgot(partition, id);
                }
                done.finish(DownloadResponse::Applied);
            }
            (
                call @ (DownloadCall::Clear | DownloadCall::ClearSince { .. }),
                DownloadStoreReply::Saved,
            ) => {
                let since = match call {
                    DownloadCall::ClearSince { since } => since,
                    _ => i64::MIN,
                };
                self.retries
                    .borrow_mut()
                    .retain(|(owner, ..)| *owner != partition);
                let mut cleared = Vec::new();
                self.recent.borrow_mut().retain(|(owner, record)| {
                    let keep = owner.profile() != partition.profile()
                        || !record.state.terminal()
                        || record.created_at < since;
                    if !keep {
                        cleared.push(record.id);
                    }
                    keep
                });
                let mut forgotten = self.forgotten.borrow_mut();
                for id in cleared {
                    forgotten.push_front((partition.profile(), id));
                }
                while forgotten.len() > RECENT_LIMIT {
                    forgotten.pop_back();
                }
                drop(forgotten);
                self.changed(partition.profile());
                done.finish(DownloadResponse::Applied);
            }
            (_, DownloadStoreReply::Record(None)) => done.finish(DownloadResponse::Error {
                error: DownloadError::MissingFile,
            }),
            _ => done.finish(DownloadResponse::Error {
                error: DownloadError::Unavailable,
            }),
        }
    }

    fn forgot(&self, partition: Partition, id: DownloadId) {
        self.recent
            .borrow_mut()
            .retain(|(owner, record)| owner.profile() != partition.profile() || record.id != id);
        self.retries
            .borrow_mut()
            .retain(|(owner, key, _)| *owner != partition || *key != id);
        let mut forgotten = self.forgotten.borrow_mut();
        forgotten.push_front((partition.profile(), id));
        forgotten.truncate(RECENT_LIMIT);
        drop(forgotten);
        self.changed(partition.profile());
    }

    pub(super) fn verified(&self, token: u64, path: PathBuf, result: Result<(), DownloadError>) {
        let Some(request) = self.calls.borrow_mut().remove(&token) else {
            return;
        };
        if let Err(error) = result {
            request.done.finish(DownloadResponse::Error { error });
            return;
        }
        let result = match request.call {
            DownloadCall::Locate { .. } => {
                return request.done.finish(DownloadResponse::Located(path));
            }
            DownloadCall::Reveal { .. } => platform::reveal(&path),
            DownloadCall::Open { .. }
                if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf")) =>
            {
                return request.done.finish(DownloadResponse::Located(path))
            }
            DownloadCall::Open { .. } => platform::open(&path),
            _ => Err(DownloadError::Invalid),
        };
        request.done.finish(match result {
            Ok(()) => DownloadResponse::Applied,
            Err(error) => DownloadResponse::Error { error },
        });
    }

    pub(super) fn finish_directory_selection(
        self: &Rc<Self>,
        request: UiCall,
        preferences: DownloadPreferences,
    ) {
        let token = self.next_call.get();
        let Some(next) = token.checked_add(1) else {
            request.done.finish(DownloadResponse::Error {
                error: DownloadError::Capacity,
            });
            return;
        };
        self.next_call.set(next);
        self.save_preferences(token, request.partition, preferences, request.done);
    }

    fn save_preferences(
        self: &Rc<Self>,
        token: u64,
        partition: Partition,
        preferences: DownloadPreferences,
        done: DownloadCompletion,
    ) {
        if matches!(partition, Partition::Ephemeral(_)) {
            let mut current = self
                .preferences
                .borrow()
                .get(&partition.profile())
                .cloned()
                .unwrap_or_default();
            current.directory = preferences.directory;
            current.directory_identity = preferences.directory_identity;
            let preferences = current;
            self.preferences
                .borrow_mut()
                .insert(partition.profile(), preferences.clone());
            done.finish(DownloadResponse::Preferences {
                site_downloads_require_confirmation: false,
                preferences,
                supported: true,
            });
            return;
        }
        self.calls.borrow_mut().insert(
            token,
            UiCall {
                partition,
                call: DownloadCall::Preferences,
                done,
            },
        );
        let (Some(path), Some(identity)) = (preferences.directory, preferences.directory_identity)
        else {
            self.ui_reply(token, DownloadStoreReply::Error(DownloadError::Invalid));
            return;
        };
        self.ui_store(
            token,
            partition,
            DownloadStoreCall::SetPreferences(DownloadPreferenceChange::Directory {
                path,
                identity,
            }),
        );
    }
}
