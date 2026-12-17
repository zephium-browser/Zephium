use std::io::Read;

use serde_json::{json, Value};

use crate::args::{
    self, AgentCommand, AreaCommand, ClientCommand, Command, DeskCommand, DeskThing, NoteCommand,
    OpenTarget, ProjectCommand, TabCommand, TaskCommand, TaskFields, TaskFilters, Topic,
};
use crate::browser::Input;
use crate::error::Failure;

const NOTE_LIMIT: usize = 64 * 1024;
const MESSAGE_LIMIT: usize = 16 * 1024;
const COMMENT_LIMIT: usize = 4000;

pub enum Request {
    Call(Call),
    Follow(Call),
    Watch(Vec<String>),
    Open(Value),
}

pub struct Call {
    pub action: &'static str,
    pub params: Value,
}

impl Call {
    pub fn needs_confirmation(&self) -> bool {
        (self.action == "browser.session"
            && self.params["request"]["op"] == "start"
            && self.params["request"]["local_edits"] == true)
            || matches!(
                self.action,
                "tasks.delete"
                    | "notes.delete"
                    | "tabs.close"
                    | "tabs.navigate"
                    | "agents.start"
                    | "agents.stop"
            )
    }
}

pub fn prepare(
    command: Option<Command>,
    area: Option<String>,
    stdin: &mut impl Read,
) -> Result<Request, Failure> {
    let request = match command {
        None => call("status", json!({})),
        Some(Command::Today) => call("today", json!({})),
        Some(Command::Add { text }) => {
            let text = zephium_control::catalog::types::CaptureText::try_from(text.join(" "))
                .map_err(|_| Failure::usage("Enter a task of 1 to 2,000 bytes."))?;
            call("tasks.capture", json!({ "text": text }))
        }
        Some(Command::Tasks { filters, command }) => match command {
            None => tasks_list(filters, area),
            Some(TaskCommand::List(list)) => {
                let filters = TaskFilters {
                    view: list.view.or(filters.view),
                    state: list.state.or(filters.state),
                    project: list.project.or(filters.project),
                    mine: list.mine || filters.mine,
                    agents: list.agents || filters.agents,
                };
                if filters.mine && filters.agents {
                    return Err(Failure::usage("Choose either --mine or --agents."));
                }
                tasks_list(filters, area)
            }
            Some(TaskCommand::Add { title, fields }) => {
                let mut params = task_fields(fields, area);
                params["title"] = json!(title);
                call("tasks.create", params)
            }
            Some(TaskCommand::Show { task }) => call("tasks.read", json!({ "task": task })),
            Some(TaskCommand::Done { task }) => task_state(task, "done"),
            Some(TaskCommand::Reopen { task }) => task_state(task, "ready"),
            Some(TaskCommand::Wait { task }) => task_state(task, "waiting"),
            Some(TaskCommand::Cancel { task }) => task_state(task, "cancelled"),
            Some(TaskCommand::Link { task, url }) => {
                let url = zephium_control::catalog::types::LinkUrl::try_from(url)
                    .map_err(|_| Failure::usage("Enter an HTTP or HTTPS link."))?;
                call("tasks.link", json!({ "task": task, "url": url }))
            }
            Some(TaskCommand::Comment { task, text }) => {
                let text = read_text(text, stdin, COMMENT_LIMIT)?;
                let text = zephium_control::catalog::types::CommentText::try_from(text)
                    .map_err(|_| Failure::usage("Enter a comment of 1 to 4,000 bytes."))?;
                call("tasks.comment", json!({ "task": task, "text": text }))
            }
            Some(TaskCommand::Edit {
                task,
                title,
                fields,
                no_due,
                state,
            }) => {
                let mut params = task_fields(fields, area);
                if let Some(title) = title {
                    params["title"] = json!(title);
                }
                if let Some(state) = state {
                    params["state"] = json!(args::value(state));
                }
                if no_due {
                    params["due"] = Value::Null;
                }
                if params.as_object().is_some_and(|fields| fields.is_empty()) {
                    return Err(Failure::usage("Pass at least one task field to edit."));
                }
                params["task"] = json!(task);
                Request::Call(Call {
                    action: "tasks.update",
                    params,
                })
            }
            Some(TaskCommand::Rm { task }) => call("tasks.delete", json!({ "task": task })),
        },
        Some(Command::Notes { filter, command }) => match command {
            None => call("notes.list", json!({ "task": filter.task })),
            Some(NoteCommand::List(filter)) => call("notes.list", json!({ "task": filter.task })),
            Some(NoteCommand::Add { filter, text }) => {
                let text = read_text(text, stdin, NOTE_LIMIT)?;
                call("notes.create", json!({ "text": text, "task": filter.task }))
            }
            Some(NoteCommand::Show { note }) => call("notes.read", json!({ "note": note })),
            Some(NoteCommand::Append { note, text }) => {
                let text = read_text(text, stdin, NOTE_LIMIT)?;
                call("notes.append", json!({ "note": note, "text": text }))
            }
            Some(NoteCommand::Rm { note }) => call("notes.delete", json!({ "note": note })),
        },
        Some(Command::Workspace {
            workspace,
            revision,
            command,
        }) => return command.request(area, workspace, revision),
        Some(Command::Desk { command }) => match command {
            None | Some(DeskCommand::Show) => call("desk.read", json!({ "space": area })),
            Some(DeskCommand::Focus { task }) => call("desk.focus", json!({ "task": task })),
            Some(DeskCommand::Add {
                thing: DeskThing::Page { url, filter },
            }) => call(
                "desk.add",
                json!({ "kind": "page", "url": url, "task": filter.task }),
            ),
            Some(DeskCommand::Add {
                thing: DeskThing::Note { text, filter },
            }) => {
                let text = read_text(text, stdin, NOTE_LIMIT)?;
                call(
                    "desk.add",
                    json!({ "kind": "note", "text": text, "task": filter.task }),
                )
            }
        },
        Some(Command::Session { params, command }) => {
            return Input::Session(params, command).request(stdin)
        }
        Some(Command::Tab {
            params,
            session,
            command,
        }) => return Input::Tab(params, session, command).request(stdin),
        Some(Command::Go { target, url }) => return Input::Go(target, url).request(stdin),
        Some(Command::Snapshot {
            target,
            scope,
            since,
        }) => return Input::Snapshot(target, scope, since).request(stdin),
        Some(Command::Read { target, scope }) => return Input::Read(target, scope).request(stdin),
        Some(Command::Act {
            target,
            revision,
            command,
        }) => return Input::Act(target, revision, command).request(stdin),
        Some(Command::Wait {
            target,
            text,
            url,
            reference,
            revision,
            ref_state,
            timeout_ms,
        }) => {
            return Input::Wait(
                target, text, url, reference, revision, ref_state, timeout_ms,
            )
            .request(stdin)
        }
        Some(Command::Shot { target, marks }) => return Input::Shot(target, marks).request(stdin),
        Some(Command::Download { target, action }) => {
            return Input::Download(target, action).request(stdin)
        }
        Some(Command::Tabs { command }) => match command {
            None | Some(TabCommand::List) => call("tabs.list", json!({ "space": area })),
            Some(TabCommand::Open { url, front, filter }) => call(
                "tabs.open",
                json!({ "url": url, "background": !front, "task": filter.task }),
            ),
            Some(TabCommand::Focus { tab }) => call("tabs.focus", json!({ "tab": tab })),
            Some(TabCommand::Close { tab }) => call("tabs.close", json!({ "tab": tab })),
            Some(TabCommand::Go { tab, url }) => {
                call("tabs.navigate", json!({ "tab": tab, "url": url }))
            }
            Some(TabCommand::Read { tab }) => call("pages.read", json!({ "tab": tab })),
        },
        Some(Command::Search {
            query,
            web,
            kinds,
            limit,
        }) => {
            if query.trim().is_empty() || query.chars().count() > 200 {
                return Err(Failure::usage(
                    "Enter a search query of 1 to 200 characters.",
                ));
            }
            if web {
                call("search.web", json!({ "query": query, "space": area }))
            } else {
                let kinds = (!kinds.is_empty())
                    .then(|| kinds.into_iter().map(args::value).collect::<Vec<_>>());
                call(
                    "search.local",
                    json!({ "query": query, "kinds": kinds, "limit": limit }),
                )
            }
        }
        Some(Command::Time { range }) => call("time.read", json!({ "range": args::value(range) })),
        Some(Command::Areas { command }) => match command {
            None | Some(AreaCommand::List) => call("areas.list", json!({})),
            Some(AreaCommand::Switch { area }) => call("areas.switch", json!({ "area": area })),
        },
        Some(Command::Projects { command }) => match command {
            None | Some(ProjectCommand::List) => call("projects.list", json!({ "area": area })),
            Some(ProjectCommand::Add {
                title,
                goal,
                target,
            }) => call(
                "projects.create",
                json!({ "title": title, "area": area, "goal": goal, "target": target }),
            ),
            Some(ProjectCommand::Edit {
                project,
                title,
                goal,
                state,
                start,
                target,
                expect_revision,
            }) => {
                if title.is_none()
                    && goal.is_none()
                    && state.is_none()
                    && start.is_none()
                    && target.is_none()
                {
                    return Err(Failure::usage("Pass at least one project field to edit."));
                }
                call(
                    "projects.update",
                    json!({
                        "project": project, "title": title, "goal": goal,
                        "state": state.map(args::value), "start": start, "target": target,
                        "expect_revision": expect_revision,
                    }),
                )
            }
        },
        Some(Command::Agents { filter, command }) => match command {
            None => call("agents.list", json!({ "task": filter.task })),
            Some(AgentCommand::List(filter)) => call("agents.list", json!({ "task": filter.task })),
            Some(AgentCommand::Show { session, follow }) => {
                let call = Call {
                    action: "agents.read",
                    params: json!({ "session": session }),
                };
                if follow {
                    Request::Follow(call)
                } else {
                    Request::Call(call)
                }
            }
            Some(AgentCommand::Send { session, text }) => {
                let text = read_text(text, stdin, MESSAGE_LIMIT)?;
                call("agents.send", json!({ "session": session, "text": text }))
            }
            Some(AgentCommand::Stop { session }) => {
                call("agents.stop", json!({ "session": session }))
            }
            Some(AgentCommand::Start {
                provider,
                folder,
                mode,
                model,
                filter,
                text,
            }) => {
                let folder = std::path::absolute(folder).map_err(|_| {
                    Failure::usage("Pass an accessible working folder with --folder.")
                })?;
                let folder = folder
                    .to_str()
                    .ok_or_else(|| Failure::usage("Pass a working folder with a UTF-8 path."))?;
                let text = read_text(text, stdin, MESSAGE_LIMIT)?;
                call(
                    "agents.start",
                    json!({
                        "provider": provider, "folder": folder, "mode": mode.map(args::value),
                        "model": model, "task": filter.task, "text": text
                    }),
                )
            }
        },
        Some(Command::Inbox { kind }) => call(
            "inbox.list",
            json!({ "kind": kind.map(args::InboxKind::wire) }),
        ),
        Some(Command::Needs) => call("needs.list", json!({})),
        Some(Command::Watch { topics }) => {
            Request::Watch(topics.into_iter().map(args::value).collect())
        }
        Some(Command::Open { target }) => Request::Open(match target {
            None => json!({}),
            Some(OpenTarget::Task { task }) => json!({ "task": task }),
            Some(OpenTarget::Tab { tab }) => json!({ "tab": tab }),
            Some(OpenTarget::Session { session }) => json!({ "session": session }),
            Some(OpenTarget::Inbox) => json!({ "inbox": true }),
        }),
        Some(Command::Clients { command }) => match command {
            None | Some(ClientCommand::List) => call("clients.list", json!({})),
            Some(ClientCommand::Revoke { client }) => {
                call("clients.revoke", json!({ "client": client }))
            }
        },
        Some(Command::Mcp { .. } | Command::Completions { .. } | Command::Skill { .. }) => {
            unreachable!()
        }
    };
    Ok(request)
}

pub fn follow_topics() -> Vec<String> {
    vec![args::value(Topic::Agents)]
}

fn tasks_list(filters: TaskFilters, area: Option<String>) -> Request {
    let owner = if filters.mine {
        Some("you")
    } else if filters.agents {
        Some("agent")
    } else {
        None
    };
    call(
        "tasks.list",
        json!({
            "state": filters.state.map(args::value), "owner": owner, "area": area,
            "project": filters.project, "view": filters.view.map(args::value),
        }),
    )
}

fn task_state(task: String, state: &'static str) -> Request {
    call("tasks.update", json!({ "task": task, "state": state }))
}

fn call(action: &'static str, params: Value) -> Request {
    Request::Call(Call {
        action,
        params: omit_absent(params),
    })
}

fn omit_absent(mut params: Value) -> Value {
    params
        .as_object_mut()
        .expect("action parameters are objects")
        .retain(|_, value| !value.is_null());
    params
}

fn task_fields(fields: TaskFields, area: Option<String>) -> Value {
    omit_absent(json!({
        "area": area, "project": fields.project, "due": fields.due, "time": fields.time,
        "repeat": fields.repeat, "owner": fields.owner.map(args::value), "agent": fields.agent,
        "priority": fields.priority.map(args::value), "next": fields.next,
    }))
}

fn read_text(text: String, stdin: &mut impl Read, limit: usize) -> Result<String, Failure> {
    let text = if text == "-" {
        let mut bytes = Vec::new();
        stdin
            .take((limit + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| {
                Failure::usage("Could not read stdin. Pipe UTF-8 text or pass it as an argument.")
            })?;
        if bytes.len() > limit {
            return Err(Failure::usage(format!(
                "Text is too long. Use at most {limit} bytes."
            )));
        }
        String::from_utf8(bytes).map_err(|_| Failure::usage("Pipe UTF-8 text to stdin."))?
    } else {
        text
    };
    if text.len() > limit {
        return Err(Failure::usage(format!(
            "Text is too long. Use at most {limit} bytes."
        )));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn parse(args: &[&str], mut stdin: &[u8]) -> Result<Request, Failure> {
        let cli = args::Cli::try_parse_from(std::iter::once("zephium").chain(args.iter().copied()))
            .unwrap();
        prepare(cli.command, cli.selected_area, &mut stdin)
    }

    fn assert_call(args: &[&str], action: &str, params: Value) {
        let Request::Call(call) = parse(args, b"").unwrap() else {
            panic!("expected a call")
        };
        assert_eq!(call.action, action);
        assert_eq!(call.params, params);
    }

    #[test]
    fn translates_catalog_parameters_and_default_subcommands() {
        assert_call(&[], "status", json!({}));
        assert_call(
            &["tasks", "--state", "needs_you", "--mine", "--space", "Work"],
            "tasks.list",
            json!({"state":"needs_you","owner":"you","area":"Work"}),
        );
        assert_call(
            &["tasks", "list", "--agents"],
            "tasks.list",
            json!({"owner":"agent"}),
        );
        assert_call(
            &["tasks", "edit", "7K2Q", "--no-due"],
            "tasks.update",
            json!({"task":"7K2Q","due":null}),
        );
        assert_call(
            &["tasks", "edit", "7K2Q", "--title", "Draft"],
            "tasks.update",
            json!({"task":"7K2Q","title":"Draft"}),
        );
        assert_call(
            &["tasks", "add", "Draft", "--due", "fri"],
            "tasks.create",
            json!({"title":"Draft","due":"fri"}),
        );
        assert_call(
            &["notes", "list", "--task", "7K2Q"],
            "notes.list",
            json!({"task":"7K2Q"}),
        );
        assert_call(
            &["tabs", "open", "https://example.test"],
            "tabs.open",
            json!({"url":"https://example.test","background":true}),
        );
        assert_call(
            &["tabs", "open", "about:blank", "--front", "--task", "7K2Q"],
            "tabs.open",
            json!({"url":"about:blank","background":false,"task":"7K2Q"}),
        );
        assert_call(&["time"], "time.read", json!({"range":"today"}));
        assert_call(
            &["search", "draft", "--kinds", "task,note", "--limit", "3"],
            "search.local",
            json!({"query":"draft","kinds":["task","note"],"limit":3}),
        );
        assert_call(
            &["clients", "revoke", "7K2Q"],
            "clients.revoke",
            json!({"client":"7K2Q"}),
        );
    }

    #[test]
    fn workspace_edits_require_the_scope_and_revision() {
        let space = "00000000000000000000000001";
        let workspace = "00000000000000000000000002";
        let args = [
            "workspace",
            "--space",
            space,
            "--workspace",
            workspace,
            "write",
            "Title",
        ];
        assert!(parse(&args, b"").is_err());
        assert_call(
            &[&args[..], &["--revision", "5"]].concat(),
            "workspace.change",
            json!({"space":space,"workspace":workspace,"revision":5,"request":{"op":"note","text":"Title"}}),
        );
    }

    #[test]
    fn bounds_stdin_and_refuses_invalid_text() {
        for args in [&["notes", "add"][..], &["notes", "add", "-"][..]] {
            let Request::Call(call) = parse(args, b"Hello\n").unwrap() else {
                panic!("expected a call")
            };
            assert_eq!(call.params["text"], "Hello\n");
            assert!(parse(args, &[0xff]).is_err());
            assert!(parse(args, &vec![b'a'; NOTE_LIMIT + 1]).is_err());
            assert!(parse(args, &vec![b'a'; NOTE_LIMIT]).is_ok());
        }
        assert!(parse(
            &["agents", "send", "7K2Q", "-"],
            &vec![b'a'; MESSAGE_LIMIT + 1]
        )
        .is_err());
        assert!(parse(&["tasks", "edit", "7K2Q"], b"").is_err());
    }

    #[test]
    fn clap_refuses_ambiguous_or_invalid_flags() {
        use clap::CommandFactory;
        args::Cli::command().debug_assert();
        for args in [
            &["tasks", "--mine", "--agents"][..],
            &["tasks", "edit", "7K2Q", "--due", "today", "--no-due"],
            &["search", "draft", "--limit", "51"],
            &["search", "draft", "--web", "--kinds", "history"],
            &["agents", "start", "acp:", "draft"],
            &["agents", "start", "codex", "--mode", "full_access", "draft"],
            &["needs", "allow"],
        ] {
            assert!(args::Cli::try_parse_from(
                std::iter::once("zephium").chain(args.iter().copied())
            )
            .is_err());
        }
    }
}

#[cfg(test)]
mod system_tests {
    use super::*;
    use clap::Parser;
    use zephium_control::catalog::Name;

    fn prepare_args(args: &[&str], mut stdin: &[u8]) -> Result<Request, Failure> {
        let cli = args::Cli::try_parse_from(std::iter::once("zephium").chain(args.iter().copied()))
            .unwrap();
        prepare(cli.command, cli.selected_area, &mut stdin)
    }

    #[test]
    fn stage_three_commands_match_catalog_and_preserve_date_text() {
        for (args, name, expected) in [
            (
                &["add", "Reply to the sponsor", "tomorrow", "#youtube"][..],
                Name::TasksCapture,
                json!({"text":"Reply to the sponsor tomorrow #youtube"}),
            ),
            (
                &[
                    "tasks",
                    "--view",
                    "upcoming",
                    "--area",
                    "My area",
                    "--project",
                    "Release",
                    "--state",
                    "todo",
                ],
                Name::TasksList,
                json!({"view":"upcoming","area":"My area","project":"Release","state":"ready"}),
            ),
            (
                &[
                    "tasks",
                    "add",
                    "Draft",
                    "--area",
                    "Work",
                    "--due",
                    "fri",
                    "--time",
                    "9 am",
                    "--repeat",
                    "every monday",
                    "--owner",
                    "both",
                    "--agent",
                    "acp:local",
                    "--priority",
                    "urgent",
                    "--next",
                    "Read the notes",
                ],
                Name::TasksCreate,
                json!({"title":"Draft","area":"Work","due":"fri","time":"9 am","repeat":"every monday",
                    "owner":"both","agent":"acp:local","priority":"urgent","next":"Read the notes"}),
            ),
            (
                &["tasks", "edit", "7K2Q", "--area", "Work", "--state", "todo"],
                Name::TasksUpdate,
                json!({"task":"7K2Q","area":"Work","state":"ready"}),
            ),
            (
                &["tasks", "cancel", "7K2Q"],
                Name::TasksUpdate,
                json!({"task":"7K2Q","state":"cancelled"}),
            ),
            (
                &["tasks", "comment", "7K2Q", "-"],
                Name::TasksComment,
                json!({"task":"7K2Q","text":"From stdin\n"}),
            ),
            (
                &["tasks", "link", "7K2Q", "https://example.org/"],
                Name::TasksLink,
                json!({"task":"7K2Q","url":"https://example.org/"}),
            ),
            (
                &[
                    "projects",
                    "add",
                    "Release",
                    "--area",
                    "Work",
                    "--target",
                    "next monday",
                ],
                Name::ProjectsCreate,
                json!({"title":"Release","area":"Work","target":"next monday"}),
            ),
            (
                &[
                    "projects",
                    "edit",
                    "Release",
                    "--state",
                    "paused",
                    "--start",
                    "today",
                    "--expect-revision",
                    "2",
                ],
                Name::ProjectsUpdate,
                json!({"project":"Release","state":"paused","start":"today","expect_revision":2}),
            ),
            (
                &["spaces", "switch", "My area"],
                Name::AreasSwitch,
                json!({"area":"My area"}),
            ),
            (
                &["inbox", "--kind", "results"],
                Name::InboxList,
                json!({"kind":"result"}),
            ),
        ] {
            let Request::Call(call) = prepare_args(args, b"From stdin\n").unwrap() else {
                panic!("expected a call");
            };
            assert_eq!(call.action, name.wire());
            assert_eq!(call.params, expected);
            assert!(name.parse(call.params).is_ok());
        }
        for target in ["inbox", "needs"] {
            assert!(matches!(
                prepare_args(&["open", target], b"").unwrap(),
                Request::Open(target) if target == json!({"inbox":true})
            ));
        }
        assert!(matches!(
            prepare_args(&["watch","--topics","tasks,inbox"], b"").unwrap(),
            Request::Watch(topics) if topics == ["tasks", "inbox"]
        ));
    }

    #[test]
    fn stage_three_parse_errors_precede_connection() {
        for (args, message) in [
            (
                &["tasks", "edit", "7K2Q", "--state", "running"][..],
                "Zephium sets that state itself",
            ),
            (
                &["tasks", "edit", "7K2Q", "--state", "needs_you"],
                "Zephium sets that state itself",
            ),
            (
                &["tasks", "add", "Draft", "--agent", "acp:a/b"],
                "choose codex",
            ),
            (&["inbox", "answer"], "unexpected argument"),
        ] {
            let error =
                args::Cli::try_parse_from(std::iter::once("zephium").chain(args.iter().copied()))
                    .err()
                    .unwrap();
            assert!(error.to_string().contains(message), "{error}");
        }
        for (args, stdin) in [
            (
                &["tasks", "link", "7K2Q", "javascript:alert(1)"][..],
                &b""[..],
            ),
            (&["tasks", "comment", "7K2Q", "-"], &b"\xff"[..]),
            (
                &["tasks", "comment", "7K2Q", "-"],
                &vec![b'x'; COMMENT_LIMIT + 1],
            ),
            (&["projects", "edit", "Release"], &b""[..]),
        ] {
            assert!(prepare_args(args, stdin).is_err());
        }
        assert!(prepare_args(&["add", &"é".repeat(1001)], b"").is_err());
    }
}
