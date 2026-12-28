use std::sync::{Arc, Mutex};
use windows::{
    core::{IInspectable, HSTRING},
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{
        ToastDismissalReason, ToastDismissedEventArgs, ToastFailedEventArgs, ToastNotification,
        ToastNotificationManager, ToastNotifier,
    },
};

pub struct SystemNotice {
    notifier: Option<ToastNotifier>,
    toast: ToastNotification,
    click: i64,
    dismiss: Option<i64>,
    failed: Option<i64>,
}

impl SystemNotice {
    pub fn show(
        site: &str,
        title: &str,
        body: &str,
        answer: impl Fn(bool) + Send + Sync + 'static,
    ) -> Option<Self> {
        let xml = XmlDocument::new().ok()?;
        xml.LoadXml(&HSTRING::from(r#"<toast><visual><binding template="ToastGeneric"><text/><text/><text/></binding></visual></toast>"#)).ok()?;
        let nodes = xml.GetElementsByTagName(&HSTRING::from("text")).ok()?;
        for (i, text) in [site, title, body].into_iter().enumerate() {
            nodes
                .Item(i as u32)
                .ok()?
                .SetInnerText(&HSTRING::from(text))
                .ok()?;
        }
        let toast = ToastNotification::CreateToastNotification(&xml).ok()?;
        // The UI thread already owns an OLE STA. These callbacks can run on
        // other threads, so send just one answer back to the owning window.
        let answer = Arc::new(Mutex::new(Some(answer)));
        let open = answer.clone();
        let activation = TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, _| {
            let send = open.lock().ok().and_then(|mut slot| slot.take());
            if let Some(send) = send {
                send(true);
            }
            Ok(())
        });
        let click = toast.Activated(&activation).ok()?;
        // Own each token as soon as it exists, even on partial installation.
        let mut live = Self {
            notifier: None,
            toast,
            click,
            dismiss: None,
            failed: None,
        };
        let close = answer.clone();
        live.dismiss = Some(
            live.toast
                .Dismissed(&TypedEventHandler::<
                    ToastNotification,
                    ToastDismissedEventArgs,
                >::new(move |_, args| {
                    if args.as_ref().and_then(|event| event.Reason().ok())
                        == Some(ToastDismissalReason::UserCanceled)
                    {
                        let send = close.lock().ok().and_then(|mut slot| slot.take());
                        if let Some(send) = send {
                            send(false);
                        }
                    }
                    Ok(())
                }))
                .ok()?,
        );
        live.failed = Some(
            live.toast
                .Failed(
                    &TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(
                        move |_, _| {
                            // Drop the sender to end delivery. The in-app row remains usable.
                            if let Ok(mut slot) = answer.lock() {
                                slot.take();
                            }
                            Ok(())
                        },
                    ),
                )
                .ok()?,
        );
        #[cfg(all(debug_assertions, feature = "notice-check"))]
        let checking = std::env::args_os().any(|a| a == "--check-app")
            && std::env::var("ZEPHIUM_CHECK_PART").as_deref() == Ok("notices")
            && std::env::var("ZEPHIUM_CHECK_PORT")
                .is_ok_and(|port| site == format!("http://127.0.0.1:{port}"));
        #[cfg(all(debug_assertions, feature = "notice-check"))]
        if checking && std::env::var("ZEPHIUM_CHECK_ONLY").as_deref() == Ok("native-notices") {
            // Exercise the actual registered delegate even on a bare checkout
            // without a registered identity. Only the banner journey calls Show.
            activation.Invoke(&live.toast, None::<&IInspectable>).ok()?;
            println!("PASS activation delegate invoked");
            return Some(live);
        }
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
            crate::launch::bundle_identifier(),
        ))
        .ok()?;
        notifier.Show(&live.toast).ok()?;
        live.notifier = Some(notifier);
        #[cfg(all(debug_assertions, feature = "notice-check"))]
        if checking {
            println!("PASS toast submitted");
        }
        Some(live)
    }
}
impl Drop for SystemNotice {
    fn drop(&mut self) {
        let _ = self.toast.RemoveActivated(self.click);
        if let Some(token) = self.dismiss {
            let _ = self.toast.RemoveDismissed(token);
        }
        if let Some(token) = self.failed {
            let _ = self.toast.RemoveFailed(token);
        }
        if let Some(notifier) = &self.notifier {
            let _ = notifier.Hide(&self.toast);
        }
    }
}
