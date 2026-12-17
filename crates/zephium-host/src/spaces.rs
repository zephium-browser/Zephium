use crate::Client;
use zephium_app::{Command, Handle, SpaceCommand};
use zephium_core::ids::{ItemId, SpaceId};
use zephium_core::spaces::{SpaceIcon, SpaceLook, SpaceTheme};
use zephium_ipc::{OperationAdmission, SpaceIconView, SpaceThemeView};
#[derive(Clone, Debug, serde::Deserialize, specta::Type)]
pub struct SpaceLookInputV1 {
    pub icon: Option<SpaceIconView>,
    pub color: u8,
    pub theme: Option<SpaceThemeView>,
}

impl SpaceLookInputV1 {
    fn look(self) -> Option<SpaceLook> {
        let look = SpaceLook {
            icon: self.icon.map(|icon| match icon {
                SpaceIconView::Symbol { index } => SpaceIcon::Symbol(index),
                SpaceIconView::Emoji { text } => SpaceIcon::Emoji(text),
            }),
            color: self.color,
            theme: self.theme.map(|theme| match theme {
                SpaceThemeView::Preset { id } => SpaceTheme::Preset(id),
                SpaceThemeView::Custom { seeds } => SpaceTheme::Custom(seeds),
            }),
        };
        look.valid().then_some(look)
    }
}
fn space_of(value: &str) -> Option<SpaceId> {
    SpaceId::parse(value).filter(|id| id.to_string() == value)
}

fn dispatch(app: &Client, shell: &Handle, command: SpaceCommand) -> OperationAdmission {
    super::dispatch_operation(app, shell, Command::Space(Box::new(command)))
}

pub fn spaces_create(caller: &Client, name: String, look: SpaceLookInputV1) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() || !super::bounded(&name, super::MAX_PROFILE_NAME_BYTES) {
        return super::rejected_operation();
    }
    let Some(look) = look.look() else {
        return super::rejected_operation();
    };
    dispatch(caller, &shell, SpaceCommand::Create { name, look })
}

pub fn spaces_update(
    caller: &Client,
    space: String,
    name: String,
    look: SpaceLookInputV1,
) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    let (Some(id), Some(look)) = (space_of(&space), look.look()) else {
        return super::rejected_operation();
    };
    if !caller.current() || !super::bounded(&name, super::MAX_PROFILE_NAME_BYTES) {
        return super::rejected_operation();
    }
    dispatch(caller, &shell, SpaceCommand::Update { id, name, look })
}

pub fn spaces_delete(
    caller: &Client,
    space: String,
    disposal: zephium_core::areas::AreaDisposal,
) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    match space_of(&space).filter(|_| caller.current()) {
        Some(id) => dispatch(caller, &shell, SpaceCommand::Delete { id, disposal }),
        None => super::rejected_operation(),
    }
}

pub fn spaces_reorder(
    caller: &Client,
    space: String,
    before: Option<String>,
) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    let before = match before.as_deref().map(space_of) {
        None => None,
        Some(Some(id)) => Some(id),
        Some(None) => return super::rejected_operation(),
    };
    match space_of(&space).filter(|_| caller.current()) {
        Some(id) => dispatch(caller, &shell, SpaceCommand::Reorder { id, before }),
        None => super::rejected_operation(),
    }
}

pub fn spaces_switch(caller: &Client, space: String) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    match space_of(&space).filter(|_| caller.current()) {
        Some(id) => dispatch(caller, &shell, SpaceCommand::Switch(id)),
        None => super::rejected_operation(),
    }
}

/// The next (1) or previous (-1) space, for a swipe over the tab list.
pub fn spaces_step(caller: &Client, step: i8) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() || !matches!(step, -1 | 1) {
        return super::rejected_operation();
    }
    dispatch(caller, &shell, SpaceCommand::Step(step))
}

pub fn spaces_move_tab(caller: &Client, tab: String, space: String) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    let tab = ItemId::parse(&tab).filter(|_| tab.len() <= super::MAX_ITEM_ID_BYTES);
    match (tab, space_of(&space)) {
        (Some(tab), Some(space)) if caller.current() => {
            dispatch(caller, &shell, SpaceCommand::MoveTab { tab, space })
        }
        _ => super::rejected_operation(),
    }
}
