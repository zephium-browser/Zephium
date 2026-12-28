use super::*;

fn device(row: &SitePermission) -> bool {
    matches!(
        row.kind,
        SitePermissionKind::Camera | SitePermissionKind::Microphone
    )
}

// Both sources can hold old decisions after a crash. A refusal in either
// wins. Only clear a native row once its replacement has committed.
fn transfer(
    rows: &[SitePermission],
    mut persist: impl FnMut(&SitePermission) -> Result<()>,
    mut reset: impl FnMut(&SitePermission) -> Result<()>,
) -> Result<()> {
    for row in rows.iter().filter(|r| device(r)) {
        persist(row)?;
        reset(row)?;
    }
    Ok(())
}

// The owner runs on a blocking worker. Closing it must release a pending
// native reply too, including a reply racing the stop.
fn device_reply<T: Send + 'static>(
    stopping: &watch::Receiver<bool>,
    send: impl FnOnce(Box<dyn FnOnce(T) + Send>),
) -> Result<T> {
    let mut stop = stopping.clone();
    if *stop.borrow() || stop.has_changed().is_err() {
        return Err(STALE);
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    send(Box::new(move |value| {
        let _ = tx.send(value);
    }));
    tokio::runtime::Handle::current().block_on(async {
        tokio::select! {
            biased;
            _ = stop.wait_for(|v| *v) => Err(STALE),
            result = tokio::time::timeout(std::time::Duration::from_secs(8), rx) =>
                result.map_err(|_| READ)?.map_err(|_| READ),
        }
    })
}

#[cfg(windows)]
impl Service {
    pub(super) fn take_devices(
        &self,
        id: ProfileId,
        stopping: &watch::Receiver<bool>,
    ) -> Result<()> {
        let marker = format!("profile.{id}.devices.v1");
        match self.store.app_setting_readback(&marker) {
            AppSettingReadback::Value(v) if v == "done" => return Ok(()),
            AppSettingReadback::Missing => {}
            _ => return Err(READ),
        }
        let engine = self.engine()?;
        let snapshot = || {
            device_reply(stopping, |done| {
                engine.site_permission_snapshot(id, done);
            })?
            .ok_or(READ)
        };
        let rows = snapshot()?;
        transfer(
            &rows,
            |row| {
                if *stopping.borrow() {
                    return Err(STALE);
                }
                let catalog = self.catalog(id)?;
                if let Some(change) = replacement(&catalog, row)? {
                    self.save_permissions(id, catalog, change)?;
                }
                Ok(())
            },
            |row| {
                if !device_reply(stopping, |done| {
                    engine.set_site_permission(id, row.origin.clone(), row.kind, None, done);
                })? {
                    return Err(WRITE);
                }
                Ok(())
            },
        )?;
        if (rows.iter().any(device) && snapshot()?.iter().any(device))
            || *stopping.borrow()
            || !self.store.set_app_setting(marker.clone(), "done".into())
            || !self.store.flush()
            || self.store.app_setting(&marker).as_deref() != Some("done")
        {
            return Err(WRITE);
        }
        Ok(())
    }
}

fn replacement(
    catalog: &PagePermissionCatalog,
    row: &SitePermission,
) -> Result<Option<PagePermissionPatch>> {
    let old = catalog.decision(&row.origin, row.kind.page().ok_or(UNSUPPORTED)?);
    if old == Some(RememberedPagePermission::Deny) || old == Some(row.decision) {
        return Ok(None);
    }
    patch(catalog, &row.origin, row.kind, Some(row.decision)).map(Some)
}

#[test]
fn interrupted_takeover_replays_without_overriding_either_refusal() {
    use RememberedPagePermission::{Allow, Deny};
    use SitePermissionKind::{Camera, Geolocation, Microphone};
    let origin = PageOrigin::parse_exact("https://call.example").unwrap();
    let row = |kind, decision| SitePermission {
        origin: origin.clone(),
        kind,
        decision,
        scheme: None,
    };
    let mut catalog =
        PagePermissionCatalog::new(PagePermissionCatalogRevision::INITIAL, vec![]).unwrap();
    for grant in [row(Camera, Deny), row(Microphone, Allow)] {
        let change = replacement(&catalog, &grant).unwrap().unwrap();
        catalog = catalog.apply_patch(&change).unwrap().into_parts().0;
    }
    let rows = [
        row(Microphone, Deny),
        row(Camera, Allow),
        row(Geolocation, Allow),
    ];
    let mut persist = |r: &SitePermission| {
        if let Some(change) = replacement(&catalog, r)? {
            catalog = catalog.clone().apply_patch(&change).unwrap().into_parts().0;
        }
        Ok(())
    };
    assert!(transfer(&rows, &mut persist, |_| Err(WRITE)).is_err());
    let mut cleared = Vec::new();
    transfer(&rows, &mut persist, |r| {
        cleared.push(r.kind);
        Ok(())
    })
    .unwrap();
    assert_eq!(cleared, [Microphone, Camera]);
    for kind in [PagePermissionKind::Camera, PagePermissionKind::Microphone] {
        assert_eq!(catalog.decision(&origin, kind), Some(Deny));
    }
    assert!(transfer(&rows, |_| Err(WRITE), |_| panic!("lost a native refusal")).is_err());
}

#[tokio::test]
async fn closing_during_takeover_ignores_a_ready_reply_and_starts_no_more_changes() {
    let (stop, stopping) = watch::channel(false);
    tokio::task::spawn_blocking(move || {
        let result = device_reply(&stopping, |done| {
            stop.send_replace(true);
            done(true);
        });
        assert_eq!(result, Err(STALE));
        assert_eq!(
            device_reply::<bool>(&stopping, |_| panic!("late reset")),
            Err(STALE)
        );
    })
    .await
    .unwrap();
}
