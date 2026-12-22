use std::sync::Arc;
use windows::{
    core::HSTRING,
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{
        ToastDismissalReason, ToastDismissedEventArgs, ToastNotification, ToastNotificationManager,
        ToastNotifier,
    },
};

pub struct SystemNotice {
    notifier: ToastNotifier,
    toast: ToastNotification,
    click: i64,
    dismiss: i64,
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
        let notifier =
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from("app.zephium.two"))
                .ok()?;
        let toast = ToastNotification::CreateToastNotification(&xml).ok()?;
        let answer = Arc::new(answer);
        let open = answer.clone();
        let click = toast
            .Activated(&TypedEventHandler::new(move |_, _| {
                open(true);
                Ok(())
            }))
            .ok()?;
        let dismiss = toast
            .Dismissed(&TypedEventHandler::<
                ToastNotification,
                ToastDismissedEventArgs,
            >::new(move |_, args| {
                if args.as_ref().and_then(|event| event.Reason().ok())
                    == Some(ToastDismissalReason::UserCanceled)
                {
                    answer(false);
                }
                Ok(())
            }))
            .ok()?;
        notifier.Show(&toast).ok()?;
        Some(Self {
            notifier,
            toast,
            click,
            dismiss,
        })
    }
}
impl Drop for SystemNotice {
    fn drop(&mut self) {
        let _ = self.toast.RemoveActivated(self.click);
        let _ = self.toast.RemoveDismissed(self.dismiss);
        let _ = self.notifier.Hide(&self.toast);
    }
}
