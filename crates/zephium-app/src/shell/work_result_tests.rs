use super::*;

struct RecordedTurns {
    turns: Value,
    legacy: bool,
    prior: Option<WorkArtifactV1>,
    plot: Option<WorkArtifactId>,
}

impl WorkModelClient for RecordedTurns {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        _: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            let at = request
                .messages
                .iter()
                .filter(|m| matches!(m, WorkModelMessage::Assistant(_)))
                .count();
            let seen = results(&request);
            let turns = self.turns.as_array().unwrap();
            assert!(at < turns.len(), "unexpected turn {at}: {seen}");
            if self.legacy && at > 0 && turns[at - 1][0]["name"] == "finish" {
                let repair = if self.prior.is_some() {
                    "revise on the previous result"
                } else {
                    "Create one structured result"
                };
                assert!(seen.contains(repair), "{seen}");
            }
            if self.legacy && self.prior.is_some() && at == 2 {
                assert!(seen.contains("Keep the existing fields"), "{seen}");
            }
            if at > 0
                && turns[at - 1][0]
                    .pointer("/arguments/data/append")
                    .is_some_and(Value::is_object)
            {
                assert!(
                    seen.contains("data.append must be a nonempty array"),
                    "{seen}"
                );
            }
            if let Some(prior) = &self.prior {
                let WorkModelMessage::User(parts) = &request.messages[0] else {
                    panic!("initial context")
                };
                let WorkModelPart::Text(context) = &parts[0] else {
                    panic!("initial context")
                };
                let result = context
                    .lines()
                    .find_map(|line| serde_json::from_str::<Vec<Value>>(line).ok())
                    .expect("structured prior in the first turn");
                if at == 0 {
                    let bytes = serde_json::to_vec(&result).unwrap().len();
                    println!("{} continuation context: {bytes} bytes", prior.title);
                    assert!(bytes < 24 * 1024);
                }
                assert_eq!(result[0]["id"], prior.id.to_string());
                assert_eq!(result[0]["data"]["rows"].as_array().unwrap().len(), 2);
                assert_eq!(result[0]["data"]["rows"][1]["source"], "s2");
            }
            let assistant = turns[at]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let mut args = item["arguments"].clone();
                    if args["id"] == "$result" {
                        args["id"] = Value::String(self.prior.as_ref().unwrap().id.to_string());
                    }
                    if args["id"] == "$plot" {
                        args["id"] = Value::String(self.plot.unwrap().to_string());
                    }
                    call(
                        &format!("call_{at}_{i}"),
                        item["name"].as_str().unwrap(),
                        args,
                    )
                })
                .collect();
            Ok(WorkModelOutcome {
                stop: WorkModelStop::ToolUse,
                usage: WorkModelUsage {
                    input_tokens: 1000,
                    output_tokens: 100,
                    ..Default::default()
                },
                assistant,
            })
        })
    }
}

fn criteria(case: usize) -> [&'static str; 2] {
    if case == 0 {
        ["workflow", "platform"]
    } else {
        ["per seat", "team monthly"]
    }
}

fn comparison_turns(case: usize, tape: &Value, index: usize) -> Value {
    let fields = criteria(case);
    let mut turns = Vec::new();
    if index == 0 {
        turns.push(json!([{"name":"plan_comparison","arguments":{"fields":fields}}]));
    }
    let pages = &tape["pages"].as_array().unwrap()[if index == 0 { 0..2 } else { 2..3 }];
    turns.push(json!(pages.iter().map(|p|json!({"name":"web_fetch","arguments":{"url":p["url"], "intent":"Checking the published comparison details","field":fields[0]}})).collect::<Vec<_>>()));
    let observations = pages.iter().enumerate().map(|(i,p)| {
        let terms: Vec<_> = p["claim"].as_str().unwrap().split(" · ").collect();
        let source = format!("s{}", if index == 0 {i+1} else {3});
        let facts: Vec<_> = fields.iter().zip(&terms[1..]).map(|(f,v)| json!({"source":source,"field":f,"value":v})).collect();
        json!({"name":"record_candidate","arguments":{"source":source,"name":terms[0],"facts":facts}})
    }).collect::<Vec<_>>();
    turns.push(json!(observations));
    turns.push(json!([{"name":"finish","arguments":{"title":"Compared options","winner":"c1"}}]));
    json!(turns)
}

fn comparison_preview(
    shell: &mut crate::Shell,
    command: crate::Command,
    tape: &Value,
    case: usize,
) {
    let crate::Command::WorkDocument(submission) = command else {
        return shell.handle(command);
    };
    let payload = submission.take().unwrap();
    if let port::WorkRequest::ReadEvidence { link, .. } = &payload.request {
        if let Some((_, page)) =
            tape["pages"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .find(|(i, _)| {
                    link.extraction_id == WorkArtifactId::from(902 + *i as u128)
                        && link.source_id == 1
                })
        {
            let url = page["url"].as_str().unwrap();
            let terms: Vec<_> = page["claim"].as_str().unwrap().split(" · ").collect();
            let text = criteria(case)
                .iter()
                .zip(&terms[1..])
                .map(|(f, v)| format!("{f}: {v}"))
                .collect::<Vec<_>>()
                .join(" | ");
            let profile = shell.windows.focused().unwrap().profile;
            assert_eq!(Some(profile), payload.expected_owner);
            payload.reply.try_send(Ok(crate::WorkDocumentProjection {
                profile,
                reply: port::WorkReply::Evidence(WorkEvidencePreviewV1 {
                    version: 1,
                    link: link.clone(),
                    origin: url::Url::parse(url).unwrap().origin().ascii_serialization(),
                    role: "paragraph".into(),
                    source_bytes: text.len().to_string(),
                    text,
                    truncated: false,
                    link_destination: None,
                    source: WorkEvidenceSourceV1::PublicPage {
                        url: url.into(),
                        title: terms[0].into(),
                    },
                }),
            }));
            return;
        }
    }
    shell.work_document(crate::WorkDocumentSubmission::resume(payload));
}

async fn replay(case: usize, legacy: bool) {
    let tape: Value =
        serde_json::from_str(include_str!("fixtures/result-continuations.json")).unwrap();
    let tape = &tape[case];
    let (mut shell, queue, handle, profile) =
        fixture(Arc::new(zephium_store::SqliteStore::in_memory().unwrap()));
    let create = handle
        .work_document(WorkIntent::Create {
            objective: if legacy {
                [
                    "List browser workflows and platforms in a table",
                    "List Linear and Jira team costs in a table",
                ][case]
                    .into()
            } else {
                tape["requests"][0].as_str().unwrap().into()
            },
        })
        .unwrap();
    let work = create.work_id().unwrap();
    drive(&mut shell, &queue, create).await.unwrap();
    let service = WorkLeadService::new(handle.clone());
    let mut revision = WorkRevision::INITIAL;
    let mut previous: Option<WorkArtifactV1> = None;
    let mut plot = None;
    for (index, turns) in tape["runs"].as_array().unwrap().iter().enumerate() {
        if index == 1 {
            let edit = handle
                .work_document(WorkIntent::Edit {
                    id: work,
                    expected: revision,
                    edit: crate::WorkUserEdit::SetObjective {
                        objective: tape["requests"][1].as_str().unwrap().into(),
                    },
                })
                .unwrap();
            let edited = drive(&mut shell, &queue, edit).await.unwrap();
            let port::WorkReply::Snapshot(snapshot) = edited.reply else {
                panic!("edited work")
            };
            revision = snapshot.revision;
        }
        let client = model(Arc::new(RecordedTurns {
            turns: if legacy {
                turns.clone()
            } else {
                comparison_turns(case, tape, index)
            },
            legacy,
            prior: previous.clone(),
            plot,
        }));
        let models = WorkLeadModels {
            lead: client.clone(),
            page: client.clone(),
            light: client,
        };
        let projection = super::super::work_planning_tests::drive_with(
            &mut shell,
            &queue,
            service.run(
                profile,
                command(work, revision),
                None,
                models,
                &Search,
                |_, request| async move {
                    let WorkStepKindV1::Read { url, .. } = &request.step else {
                        panic!("fixture page")
                    };
                    let (i, page) = tape["pages"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .enumerate()
                        .find(|(_, page)| page["url"] == *url)
                        .unwrap();
                    let mut outcome = notes(request, page["claim"].as_str().unwrap());
                    outcome.artifacts[0].evidence[0].extraction_id =
                        WorkArtifactId::from(902 + i as u128);
                    Ok(outcome)
                },
                |_| {},
            ),
            |shell, command| {
                if legacy {
                    shell.handle(command)
                } else {
                    comparison_preview(shell, command, tape, case)
                }
            },
        )
        .await
        .unwrap();
        revision = projection.work.revision;
        let run = projection.executions.last().unwrap();
        assert_eq!(run.status, WorkExecutionStatus::Completed);
        let mut sheets = run
            .artifacts
            .iter()
            .filter(|a| matches!(a.data, WorkArtifactDataV1::Sheet { .. }));
        let sheet = sheets.next().unwrap();
        assert!(sheets.next().is_none());
        assert_eq!(sheet.revises, previous.as_ref().map(|p| p.id));
        let WorkArtifactDataV1::Sheet { rows, .. } = &sheet.data else {
            unreachable!()
        };
        assert_eq!(rows.len(), 2 + index);
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(
                sheet.evidence[usize::from(row.source.unwrap())].extraction_id,
                WorkArtifactId::from(902 + i as u128)
            );
        }
        let reply = run
            .artifacts
            .iter()
            .find(|a| matches!(a.data, WorkArtifactDataV1::Reply { .. }))
            .unwrap();
        assert_eq!(reply.evidence, sheet.evidence);
        if index == 0 {
            let mut shallow = run.clone();
            shallow
                .artifacts
                .retain(|a| !matches!(a.data, WorkArtifactDataV1::Plot { .. }));
            let published = shallow
                .artifacts
                .iter_mut()
                .find(|a| a.id == sheet.id)
                .unwrap();
            let WorkArtifactDataV1::Sheet { rows, .. } = &mut published.data else {
                unreachable!()
            };
            rows.truncate(1);
            published.evidence.truncate(1);
            assert!(crate::work_lead::continuation::depth_fault(&shallow).is_some());
        }
        if case == 1 && (legacy || index > 0) {
            let chart = run
                .artifacts
                .iter()
                .find(|a| matches!(a.data, WorkArtifactDataV1::Plot { .. }))
                .unwrap();
            assert_eq!(chart.revises, plot);
            let WorkArtifactDataV1::Plot { series, .. } = &chart.data else {
                unreachable!()
            };
            assert_eq!(series[0].points.len(), rows.len());
            assert!(series[0]
                .points
                .iter()
                .zip(rows)
                .all(|(point, row)| point.x == row.cells[0]
                    && point.y.as_ref() == row.cells.get(if legacy { 2 } else { 1 })));
            assert_eq!(chart.evidence, sheet.evidence);
            plot = Some(chart.id);
        }
        previous = Some(sheet.clone());
        if index == 1 {
            let mut edited = sheet.data.clone();
            let WorkArtifactDataV1::Sheet { rows, .. } = &mut edited else {
                unreachable!()
            };
            rows[0].cells[1] = "Private editorial note".into();
            let mut reviewed = projection.clone();
            reviewed
                .executions
                .last_mut()
                .unwrap()
                .user_artifacts
                .push(WorkArtifactUserState {
                    artifact: sheet.id,
                    revision,
                    decision: None,
                    edited_data: Some(edited),
                    evidence: sheet.evidence.clone(),
                });
            assert!(crate::work_agent::has_private_blocks(&reviewed));
            assert!(
                crate::work_agent::projection_private_artifact_texts(&reviewed)
                    .iter()
                    .any(|text| text.contains("Private editorial note"))
            );
        }
    }
}

#[tokio::test]
async fn browser_shortlist_adds_aside() {
    replay(0, false).await;
}

#[tokio::test]
async fn team_pricing_adds_youtrack() {
    replay(1, false).await;
}

#[tokio::test]
async fn existing_tables_and_their_citations_survive_additive_followups() {
    replay(0, true).await;
    replay(1, true).await;
}
