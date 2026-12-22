//! The plan an answer comes with, where what the person wants takes more than
//! the answer: its steps, who does each, and the tasks they became.
use super::*;

/// Who a step is meant for, before the person has a say in it. Where work is
/// done on this computer they pick the agent and the folder themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Does {
    Person,
    Zephium,
    Code,
    #[serde(untagged)]
    Workflow {
        workflow: ResourceId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Proposed {
    pub title: String,
    pub doer: Does,
    #[serde(default)]
    pub after: Vec<u8>,
    /// What will be there once it is done, by its name.
    #[serde(default)]
    pub makes: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leg {
    pub step: PlanStep,
    /// It is work on this computer.
    #[serde(default)]
    pub code: bool,
    /// What will be there once it is done, by its name.
    #[serde(default)]
    pub makes: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Road {
    offered: Option<ResourceId>,
    pub legs: Vec<Leg>,
    /// One for each of them, once the person started it.
    pub tasks: Vec<ResourceId>,
}

/// More steps than this are no plan anybody reads.
const STEPS: usize = 12;

/// What the person does with it: gives steps to somebody else, starts it, or
/// both at once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Travel {
    pub give: Option<(Vec<usize>, Doer)>,
    pub begin: bool,
}

impl Road {
    pub(super) fn proposed(steps: Vec<Proposed>, request: &Request) -> Result<Self> {
        require((1..=STEPS).contains(&steps.len()))?;
        let legs = steps.into_iter().map(|p| {
            let title = p.title.trim().to_owned();
            let makes = p.makes.trim().to_owned();
            require(safe(&title, 160) && (makes.is_empty() || safe(&makes, 80)))?;
            let doer = match p.doer {
                Does::Person | Does::Code => Doer::Person,
                Does::Zephium => Doer::Zephium,
                Does::Workflow { workflow } => {
                    require(request.workflows.contains(&workflow))?;
                    Doer::Workflow(workflow)
                }
            };
            let code = p.doer == Does::Code;
            let assignment = Assignment {
                doer,
                review: code,
                start_ms: None,
            };
            Ok(Leg {
                step: PlanStep {
                    title,
                    assignment,
                    after: p.after,
                },
                code,
                makes,
            })
        });
        let road = Self {
            legs: legs.collect::<Result<_>>()?,
            ..Self::default()
        };
        require(valid_plan(&road.steps()))?;
        Ok(road)
    }

    pub fn steps(&self) -> Vec<PlanStep> {
        self.legs.iter().map(|leg| leg.step.clone()).collect()
    }

    /// Whether nothing is left to choose before it can start.
    pub fn ready(&self) -> bool {
        let open = |leg: &Leg| leg.code && leg.step.assignment.doer == Doer::Person;
        !self.legs.iter().any(open)
    }

    /// The person gives a step to somebody else.
    pub fn give(&mut self, at: usize, doer: Doer) -> Result<()> {
        let leg = self.legs.get_mut(at).ok_or(Error::Missing)?;
        leg.step.assignment.review = matches!(doer, Doer::Coding { .. } | Doer::Offered(_));
        // What they do themselves is no longer waiting for an agent.
        leg.code &= doer != Doer::Person;
        leg.step.assignment.doer = doer;
        require(valid_plan(&self.steps()))
    }

    pub(super) async fn offer(&mut self, product: &ProductService, scope: Scope) -> Result<()> {
        let id = product.propose(scope, Proposal::Plan(self.steps())).await?;
        self.offered = Some(id);
        Ok(())
    }

    /// The person starts it as it stands.
    pub(super) async fn begin(&mut self, product: &ProductService, scope: Scope) -> Result<()> {
        let steps = self.steps();
        let edit = |edit| async {
            let base = product.snapshot(scope).await?.revision;
            product.edit(scope, base, CanvasEdit::Planner(edit)).await
        };
        // A proposal is gone with the app, or with an answer to it elsewhere.
        let asked = match self.offered.take() {
            Some(id) => edit(PlannerEdit::Approve(id, steps.clone())).await,
            None => Err(crate::Error::Missing),
        };
        let op = match asked {
            Err(crate::Error::Missing) => edit(PlannerEdit::Accept(steps)).await?,
            op => op?,
        };
        let mut tasks = Vec::with_capacity(self.legs.len());
        for change in op.changes {
            if let Change::Task(id) = change
                && !tasks.contains(&id)
            {
                tasks.push(id);
            }
        }
        require(tasks.len() == self.legs.len())?;
        self.tasks = tasks;
        Ok(())
    }
}
