use super::*;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};

const IMAGE_LIMIT: u64 = 5 << 20;

#[derive(Clone)]
pub enum AttachmentSource {
    File(PathBuf),
    Image(Arc<Mutex<File>>),
    Text(String),
}

impl AgentSessions {
    pub fn attach(
        &self,
        owner: Scope,
        kind: AttachmentKind,
        label: String,
        source: AttachmentSource,
    ) -> Result<AttachmentV1> {
        if label.is_empty() || label.len() > 512 {
            return Err(R::Invalid);
        }
        match (&kind, &source) {
            (AttachmentKind::Image, AttachmentSource::Image(file)) => {
                let meta = file
                    .lock()
                    .map_err(|_| R::Unavailable)?
                    .metadata()
                    .map_err(|_| R::Invalid)?;
                if !meta.is_file() || meta.len() > IMAGE_LIMIT {
                    return Err(R::Invalid);
                }
            }
            (AttachmentKind::File, AttachmentSource::File(path))
                if path.is_absolute() && path.to_str().is_some_and(|s| s.len() <= 4096) => {}
            (AttachmentKind::Page | AttachmentKind::Selection, AttachmentSource::Text(text))
                if text.len() <= 32768 && !text.trim().is_empty() => {}
            _ => return Err(R::Invalid),
        }
        let ticket = AttachmentRef {
            id: new_id(),
            kind,
            label,
        };
        let mut book = self.book();
        if book.closed {
            return Err(R::Unavailable);
        }
        if book.attachments.len() >= 32 {
            book.attachments.pop_front();
        }
        book.attachments.push_back((owner, ticket.clone(), source));
        Ok(AttachmentV1(ticket))
    }

    pub(super) async fn prepare_attachments(
        &self,
        owner: Scope,
        id: &SessionId,
        input: &mut TurnInput,
    ) -> Result<()> {
        if input.attachments.is_empty() {
            return Ok(());
        }
        if input.attachments.len() > 8 {
            return Err(R::Invalid);
        }
        let staged = {
            let book = self.book();
            input
                .attachments
                .iter()
                .map(|a| {
                    book.attachments
                        .iter()
                        .find(|(s, t, _)| *s == owner && t == a)
                        .map(|(_, _, source)| source.clone())
                        .ok_or(R::NotFound)
                })
                .collect::<Result<Vec<_>>>()?
        };
        let root = self.root.join(owner.profile.to_string());
        let mut refs = vec![];
        for (ticket, source) in input.attachments.iter().zip(staged) {
            match source {
                AttachmentSource::File(path) => refs.push(AttachmentRef {
                    id: path.to_str().ok_or(R::Invalid)?.into(),
                    ..ticket.clone()
                }),
                AttachmentSource::Text(block) => {
                    if input.text.len() + block.len() + 1 > 256 * 1024 {
                        return Err(R::Invalid);
                    }
                    input.text.push('\n');
                    input.text.push_str(&block);
                }
                AttachmentSource::Image(file) => {
                    let bytes = tokio::task::spawn_blocking(move || {
                        let mut file = file.lock().map_err(|_| R::Unavailable)?;
                        file.seek(SeekFrom::Start(0)).map_err(|_| R::Invalid)?;
                        let mut bytes = Vec::new();
                        (&mut *file)
                            .take(IMAGE_LIMIT + 1)
                            .read_to_end(&mut bytes)
                            .map_err(|_| R::Invalid)?;
                        if bytes.len() as u64 > IMAGE_LIMIT {
                            return Err(R::Invalid);
                        }
                        Ok(bytes)
                    })
                    .await
                    .map_err(|_| R::Unavailable)??;
                    tokio::fs::create_dir_all(&root)
                        .await
                        .map_err(|_| R::Unavailable)?;
                    refs.push(
                        zephium_agents::save_image(&root, id, &ticket.label, &bytes)
                            .await
                            .map_err(|_| R::Invalid)?,
                    );
                }
            }
        }
        input.attachments = refs;
        Ok(())
    }
}
