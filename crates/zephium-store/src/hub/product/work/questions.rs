//! Only a claimed or independently announced run can ask. Its generation
//! lives across restarts, separately from the public progress line.
use super::*;

impl ProductEdit<'_> {
    /// One independent run per program plus at most sixteen claimed slots.
    pub fn questions_for(
        &self,
        client: ResourceId,
        space: SpaceId,
    ) -> std::result::Result<Vec<(WorkspaceId, ResourceId)>, Error> {
        self.tx
            .prepare_cached(
                "SELECT w.id,q.run FROM outside_questions q JOIN runs r ON r.id=q.run
             JOIN live_workspaces w ON w.id=r.context->>'$.workspace'
             WHERE q.client=?1 AND w.space_id=?2 LIMIT 17",
            )
            .map_err(error)?
            .query_map(params![client.to_string(), space.to_string()], |r| {
                Ok((parse(r.get(0)?)?, parse(r.get(1)?)?))
            })
            .map_err(error)?
            .collect::<Result<_>>()
            .map_err(error)
    }

    pub fn task_question(
        &self,
        scope: Scope,
        task: ResourceId,
    ) -> std::result::Result<Option<TaskQuestion>, Error> {
        revision(self.tx, scope.profile).map_err(error)?;
        self.tx.query_row(
            "SELECT q.run,q.id,q.client,q.words,q.choices,q.answer IS NOT NULL,w.id
             FROM outside_questions q JOIN runs r ON r.id=q.run
             JOIN live_workspaces w ON w.id=r.context->>'$.workspace'
             WHERE w.space_id=?2 AND r.finished IS NULL AND (q.run=?1 OR q.run=(SELECT run FROM assignments WHERE task=?1))
             AND (EXISTS(SELECT 1 FROM assignments WHERE run=q.run AND client=q.client AND workspace=w.id)
               OR EXISTS(SELECT 1 FROM remote_work WHERE run=q.run AND client=q.client AND lease IS NOT NULL))",
            params![task.to_string(),scope.space.to_string()], |r| Ok(TaskQuestion {
                run:parse(r.get(0)?)?, id:parse(r.get(1)?)?,client:parse(r.get(2)?)?,words:r.get(3)?,
                choices:decode(r.get_ref(4)?.as_str()?)?,answered:r.get(5)?,workspace:parse(r.get(6)?)?,
            })).optional().map_err(error)
    }

    /// The caller collects in this same writer transaction. No reply is
    /// part of a snapshot, receipt or event.
    pub fn personal_answer(
        &self,
        run: ResourceId,
        client: ResourceId,
        question: ResourceId,
    ) -> std::result::Result<PersonalAnswer, Error> {
        self.tx.query_row("SELECT answer FROM outside_questions WHERE run=?1 AND client=?2 AND id=?3 AND answer IS NOT NULL",
            params![run.to_string(),client.to_string(),question.to_string()], |r| decode(r.get_ref(0)?.as_str()?)).map_err(error)
    }
}

impl Edit<'_> {
    pub(super) fn ask_person(
        &mut self,
        client: ResourceId,
        run: ResourceId,
        words: String,
        choices: Vec<String>,
    ) -> Result<()> {
        require(
            choices.len() <= 4
                && choices.iter().enumerate().all(|(i, c)| {
                    bounded(c, 128) && !c.chars().any(char::is_control) && !choices[..i].contains(c)
                }),
        )?;
        self.drive(Drive::Say {
            client,
            run,
            state: NeedsYou,
            line: words.clone(),
        })?;
        self.db.execute(
            "INSERT INTO outside_questions(run,id,client,words,choices) VALUES(?1,?2,?3,?4,?5)",
            params![
                run.to_string(),
                ResourceId::generate().to_string(),
                client.to_string(),
                words,
                json(&choices)?
            ],
        )?;
        Ok(())
    }

    fn question_progress(&mut self, run: ResourceId, state: TaskState, line: &str) -> Result<()> {
        self.set_run(run, state, None)?;
        self.db.execute(
            "UPDATE remote_work SET line=?2,updated=?3,lease=?3+300000 WHERE run=?1",
            params![run.to_string(), line, self.now],
        )?;
        if let Some(task) = self
            .db
            .query_row(
                "SELECT task FROM assignments WHERE run=?1",
                [run.to_string()],
                |r| parse(r.get(0)?),
            )
            .optional()?
        {
            self.update_work(task, state_of(state), line)?;
        }
        Ok(())
    }

    pub(super) fn answer_person(
        &mut self,
        run: ResourceId,
        question: ResourceId,
        answer: PersonalAnswer,
    ) -> Result<()> {
        let choice = match &answer {
            PersonalAnswer::Choice(index) => Some(*index),
            PersonalAnswer::Words(text) => {
                require(bounded(text, 4096))?;
                None
            }
        };
        found(
            self.db.execute(
                "UPDATE outside_questions SET answer=?3 WHERE run=?1 AND id=?2 AND answer IS NULL
            AND (?4 IS NULL OR ?4<json_array_length(choices))",
                params![
                    run.to_string(),
                    question.to_string(),
                    json(&answer)?,
                    choice
                ],
            )? == 1,
        )?;
        self.question_progress(
            run,
            TaskState::Waiting,
            "Answered. Waiting for the program to collect it.",
        )
    }

    pub(super) fn collect(
        &mut self,
        client: ResourceId,
        run: ResourceId,
        question: ResourceId,
        withdraw: bool,
    ) -> Result<()> {
        let line = if withdraw {
            "Question withdrawn"
        } else {
            "Answer collected"
        };
        self.question_progress(run, TaskState::Running, line)?;
        found(self.db.execute("DELETE FROM outside_questions WHERE run=?1 AND id=?2 AND client=?3 AND (answer IS NULL)=?4",
            params![run.to_string(),question.to_string(),client.to_string(),withdraw])?==1)
    }
}
