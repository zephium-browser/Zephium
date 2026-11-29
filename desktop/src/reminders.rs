use tauri::{AppHandle, Manager};
use zephium_core::ids::{ProfileId, ResourceId};

pub(super) const EVENT: &str = "zephium:reminder-activated";

#[derive(Clone, serde::Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "zephium:reminder-activated")]
pub(super) struct ReminderActivated(zephium_ipc::ReminderTarget);

type Subject = (ProfileId, ResourceId);

#[derive(Default)]
struct Activation {
    ready: bool,
    pending: Option<Subject>,
}

#[derive(Default)]
struct Routing(std::sync::Mutex<Activation>);

pub(super) fn install(app: &AppHandle) {
    app.manage(Routing::default());
    #[cfg(target_os = "macos")]
    install_delegate(app);
}

pub(super) fn ready(app: &AppHandle) {
    let (Some(shell), Some(route)) = (
        app.try_state::<zephium_app::Handle>(),
        app.try_state::<Routing>(),
    ) else {
        return;
    };
    let mut state = route.0.lock().unwrap();
    state.ready = true;
    if let Some((profile, task)) = state.pending.take() {
        shell.dispatch(zephium_app::Command::OpenReminder { profile, task });
    }
}

fn activate(app: &AppHandle, profile: ProfileId, task: ResourceId) {
    if crate::shutdown_started(app) {
        return;
    }
    let route = app.state::<Routing>();
    let mut state = route.0.lock().unwrap();
    if state.ready {
        if let Some(shell) = app.try_state::<zephium_app::Handle>() {
            shell.dispatch(zephium_app::Command::OpenReminder { profile, task });
        }
    } else {
        state.pending = Some((profile, task));
    }
}

pub(super) fn notify(app: &AppHandle, profile: ProfileId, task: ResourceId, title: &str) {
    let identifier = format!("task-{task}");
    let heading = crate::menu_text::message("tool_tasks", "Tasks");
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        crate::focus_alerts::macos::post(&identifier, &heading, title, Some(profile));
    }
    #[cfg(target_os = "windows")]
    {
        let app = app.clone();
        crate::focus_alerts::windows::post(
            &identifier,
            &heading,
            title,
            Some(Box::new(move || activate(&app, profile, task))),
        );
    }
}

#[cfg(any(target_os = "macos", test))]
fn subject(identifier: &str, group: &str) -> Option<(ProfileId, ResourceId)> {
    // Accept notifications still in the center from before activation was wired.
    let (profile, task) = if let Some(task) = identifier.strip_prefix("task-") {
        (group, task)
    } else {
        identifier.strip_prefix("task.")?.split_once('.')?
    };
    let p = ProfileId::parse(profile)?;
    let t = ResourceId::parse(task)?;
    (p.to_string() == profile && t.to_string() == task).then_some((p, t))
}

#[cfg(target_os = "macos")]
fn install_delegate(app: &AppHandle) {
    use objc2::{
        define_class, msg_send,
        rc::Retained,
        runtime::{NSObject, ProtocolObject},
        AllocAnyThread, DefinedClass,
    };
    use objc2_foundation::NSObjectProtocol;
    use objc2_user_notifications::{
        UNNotificationDefaultActionIdentifier, UNNotificationResponse, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };
    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "ZephiumReminderDelegate"]
        #[ivars = AppHandle]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}
        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn clicked(
                &self,
                _: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                done: &block2::DynBlock<dyn Fn()>,
            ) {
                if response
                    .actionIdentifier()
                    .isEqualToString(unsafe { UNNotificationDefaultActionIdentifier })
                {
                    let request = response.notification().request();
                    let id = request.identifier();
                    let group = request.content().threadIdentifier();
                    if id.length() <= 64 && group.length() <= 26 {
                        if let Some((profile, task)) = subject(&id.to_string(), &group.to_string())
                        {
                            activate(self.ivars(), profile, task);
                        }
                    }
                }
                done.call(());
            }
        }
    );
    if !crate::focus_alerts::macos::bundled() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let delegate = Delegate::alloc().set_ivars(app.clone());
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    thread_local! { static OWNER: std::cell::OnceCell<Retained<Delegate>> = const { std::cell::OnceCell::new() }; }
    OWNER.with(|owner| {
        let _ = owner.set(delegate);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notifications_route_only_canonical_reminder_subjects() {
        let (p, t) = (ProfileId::from(10), ResourceId::from(12));
        assert_eq!(subject(&format!("task-{t}"), &p.to_string()), Some((p, t)));
        assert_eq!(subject(&format!("task.{p}.{t}"), ""), Some((p, t)));
        for (id, group) in [
            ("app.zephium.focus".into(), p.to_string()),
            (format!("task-{t}"), String::new()),
            (format!("task.{p}.{t}.extra"), String::new()),
            (format!("task-{t}").to_lowercase(), p.to_string()),
        ] {
            assert_eq!(subject(&id, &group), None);
        }
    }
}
