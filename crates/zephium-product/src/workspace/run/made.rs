//! The blocks a run puts up on the canvas, what the app finds out for them
//! beside it, and the one sentence that stands over them.
use super::*;
use crate::workspace::blocks::{self, Evidence, Got, Sight, Told, Want};
use crate::workspace::{call::usage, comparison::contains_value, model};
use std::time::{Duration, Instant};
use zephium_core::{
    spoken::{self, Spoken},
    work::model::{WorkModelMessage, WorkModelPart, WorkModelToolCall, WorkModelToolChoice},
};

/// Longer nobody waits for a picture or the weather once all else is there.
const REST: Duration = Duration::from_secs(4);
/// What is said over the blocks: a sentence, and one or two under it.
const HEAD: usize = 160;
const WHY: usize = 210;

impl<H: Host + Checkpoints + 'static> Run<H> {
    /// Whether what it makes stands on the canvas as blocks.
    pub(super) fn builds(&self) -> bool {
        self.state.request.builds()
    }

    pub(super) fn has_made(&self) -> bool {
        !self.answer().made().is_empty()
    }

    /// What a workspace is called that this was made in: the few things that
    /// are held beside each other, or what the first of the parts is. Only in
    /// words they used themselves.
    pub(super) fn made_name(&self) -> Option<String> {
        const MOST: usize = 40;
        let fits = |name: &String| {
            let is_short = !name.is_empty() && name.chars().count() <= MOST;
            is_short && self.state.may_name(name)
        };
        let all = self.answer().made();
        let first = (all.iter()).find(|m| !matches!(m.what, blocks::What::Control(_)))?;
        let beside = matches!(first.what, blocks::What::Compare(_)).then(|| {
            let names = first.items().iter().map(|i| i.name.as_str());
            names.collect::<Vec<_>>().join(", ")
        });
        (beside.filter(fits)).or(Some(first.title.clone()).filter(fits))
    }

    /// Something to look at, and not only something to move.
    pub(super) fn stands_something(&self) -> bool {
        let made = self.answer().made().iter();
        made.map(|m| &m.what)
            .any(|what| !matches!(what, blocks::What::Control(_)))
    }

    /// All of it stands, and only the sentence over it is missing.
    pub(super) fn only_says(&self) -> bool {
        let mut last = self.state.sources.iter().skip(self.state.chat.fresh);
        self.builds()
            && !self.finds
            && self.stands_something()
            && self.answer().planned().is_empty()
            && !last.any(|s| s.page.is_some())
    }

    /// Puts a block up and says what of it does not stand.
    pub(super) async fn put_up(&mut self, name: &str, args: &Value) -> Result<Value> {
        let words = self.state.words();
        let seen = Evidence::new(&self.state.sources, &words);
        let Told { mut made, notes } = match self.with_sky(name, args) {
            Some(told) => told,
            None => blocks::call(name, args, seen).map_err(why)?,
        };
        // Their own map takes the place of ours.
        let ours = blocks::Made::map_of("").id;
        let ours = (made.id != ours && matches!(made.what, blocks::What::Map(_))).then_some(ours);
        let over = made.take_days(self.answer().made()).or(ours);
        let today = jiff::Zoned::now().date();
        if let Some(days) = blocks::month_meant(&words, today) {
            made.in_month(&days);
        }
        made.follow(self.answer().made());
        if let Some(again) = made.again(self.answer().made()) {
            return Err(why(again));
        }
        if let Some(there) = made.after(&self.made_before()) {
            return Err(why(there));
        }
        // A letter may well be for somebody who speaks another language.
        let letter = matches!(made.what, blocks::What::Letter(_));
        if !letter && let Some(other) = self.other_language(&made.own_words()) {
            return Err(why(other));
        }
        let (id, wants) = (made.id.clone(), made.wants());
        let same = (self.answer().made().iter()).any(|old| old.same_as(&made));
        let mut answer = self.answer().clone();
        if let Some(over) = over {
            answer.take_down(&over);
        }
        answer.put_up(made)?;
        if name == "weather" {
            answer.expect_no(args["id"].as_str().unwrap_or_default(), &id);
        }
        self.stand_card().await?;
        self.state.answer = answer;
        self.writes();
        if self.stands {
            self.says_what_is_open();
        }
        self.events.push(Event::Made);
        self.find_out(wants);
        let mut told = json!({ "shown": id });
        if same {
            told["same"] = json!("It stood there like that already. If nothing else is missing, end with your words.");
        }
        // What hangs on a block that is still to come is no fault yet.
        let board = self.answer().board(false);
        let open = board.block(&id).map_or(vec![], |m| board.unanswered(m));
        if !notes.is_empty() {
            told["left_out"] = json!(notes);
        }
        if !open.is_empty() {
            told["not_worked_out"] = json!(open);
        }
        if let Some(sum) = board.block(&id).and_then(|m| board.sum_of(m)) {
            told["comes_to"] = json!(sum);
        }
        Ok(told)
    }

    /// The part with a choice in it, and the one that is to be taken.
    fn choice(&self) -> Option<(&blocks::Made, Option<usize>)> {
        let board = self.answer().board(false);
        let mut made = self.answer().made().iter();
        let is = |m: &&blocks::Made| {
            matches!(m.what, blocks::What::Choose(_) | blocks::What::Compare(_))
        };
        let made = made.find(is)?;
        Some((made, board.taken(made)))
    }

    /// What the one they are to take costs, where nothing says so.
    fn unpriced(&self) -> Option<String> {
        let (made, taken) = self.choice()?;
        let item = self.answer().board(false).unpriced(made, taken)?;
        Some(format!(
            "What does {} cost? Look for its name and the word for price in the language of where they live, and read the page of one shop that sells it there today.",
            item.name
        ))
    }

    /// Reasons in a choice that what stands beside them takes back.
    fn loose_reasons(&self) -> Option<String> {
        let board = self.answer().board(false);
        let mut all = self.answer().made().iter();
        let loose = all.find_map(|made| {
            let loose = board.loose_reasons(made);
            (!loose.is_empty()).then_some(loose)
        })?;
        let price = |item| board.price(item).text().unwrap_or_default().to_owned();
        let told = loose.iter().map(|(item, other)| {
            format!(
                "“{}” stands at {} for {}, and {} costs {}",
                item.why,
                item.name,
                price(item),
                other.name,
                price(other)
            )
        });
        let told: Vec<_> = told.collect();
        Some(format!("That reason does not hold: {}.", told.join("; ")))
    }

    /// The sentence and the part under it take the same one. Where it names
    /// another than stands there large, that one is what they decided on last.
    pub(super) async fn take_the_named(&mut self, text: &str) -> Result<()> {
        let head = text.lines().next().unwrap_or_default();
        let Some((made, taken)) = self.choice() else {
            return Ok(());
        };
        let named = made.named_in(head);
        let (now, follows) = match &made.what {
            blocks::What::Choose(choose) => (Some(choose.taken), false),
            // What follows from what they set is worked out, and not taken.
            blocks::What::Compare(compare) => (taken, compare.follows()),
            _ => return Ok(()),
        };
        let Some(named) = named.filter(|named| !follows && Some(*named) != now) else {
            return Ok(());
        };
        self.trace(|| "the sentence takes another one, so the part does".into());
        let id = made.id.clone();
        self.state.answer.take(&id, named);
        self.stand_card().await?;
        self.events.push(Event::Made);
        Ok(())
    }

    /// Reads all of it once as they will, beside everything else.
    pub(super) fn read_it_once(&mut self, writer: &LeadModel) {
        /// After that they have waited long enough for the sentence.
        const WITHIN: Duration = Duration::from_secs(12);
        // Whoever wrote it may see what is theirs, and asks nobody else.
        let reader = writer.clone();
        let home = zephium_search::Home::get();
        let lives = home.map_or(String::new(), |home| {
            format!(
                " You live in {} and pay in {}.",
                home.country, home.currency
            )
        });
        let needs = match self.needs.is_empty() {
            true => String::new(),
            false => format!(" It hangs on this for you: {}.", self.needs.join(", ")),
        };
        let ways: Vec<_> = self.ways.all.iter().map(|(name, _)| &**name).collect();
        let ways = match ways.len() {
            0 | 1 => String::new(),
            _ => format!(" You know of these ways to it: {}.", ways.join("; ")),
        };
        let today = jiff::Zoned::now().strftime("%A, %-d %B %Y");
        let asked = format!(
            "{}\n\nToday is {today}.{lives}{needs}{ways}",
            self.state.words()
        );
        let boundary = zephium_agentic::PageDataBoundary::for_run(self.key().run.bytes());
        let parts = format!(
            "{}\n\n{}",
            self.state.chat.page,
            self.answer().board(false).aloud()
        );
        let request = model::eyes::request(&reader, asked, boundary.evidence(parts));
        self.log(Activity::Checking);
        self.work.since = Some(Instant::now());
        self.work.jobs.spawn(async move {
            let said = flow::told(reader, request, WITHIN).await;
            flow::Landed::Read(said.map(|(usage, said)| (usage, model::eyes::read(&said))))
        });
    }

    /// The parts of the plan that hang on no page.
    fn known_parts(&self) -> Vec<String> {
        let planned = self.answer().planned().iter();
        let known = planned.filter(|part| part.known);
        known
            .map(|p| format!("{} ({}, “{}”)", p.id, p.block, p.title))
            .collect()
    }

    /// Nobody waits for a page with what hangs on none: it is put up beside
    /// the reading, as soon as the plan stands.
    pub(super) fn say_what_is_known(&mut self, writer: &LeadModel) {
        const WITHIN: Duration = Duration::from_secs(25);
        let parts = self.known_parts();
        let waits = !self.work.jobs.is_empty() || !self.state.queue.is_empty();
        if parts.is_empty() || !waits || std::mem::replace(&mut self.minded, true) {
            return;
        }
        let parts = parts.join(", ");
        self.trace(|| format!("known without a page, so it is put up now: {parts}"));
        let (writer, mut request) = self.request(writer, false);
        let said = request.messages.pop().and_then(|said| match said {
            WorkModelMessage::Assistant(parts) => parts.into_iter().find_map(|part| match part {
                WorkModelPart::ToolCall(call) if call.name == "begin" => Some(call.arguments),
                _ => None,
            }),
            _ => None,
        });
        let Some(plan) = said else { return };
        let ask = format!(
            "This is how you began: {plan}. All of it is being looked for. Meanwhile they have what you know: call the function of each of these once, under its id, whole and without a page, and write no word beside it: {parts}."
        );
        let ask = WorkModelMessage::User(vec![WorkModelPart::Text(ask)]);
        request.messages.push(ask);
        request.tool_choice = WorkModelToolChoice::Required;
        self.work.mind.spawn(async move {
            let call = writer.client.call(request, &|_| {});
            let reply = tokio::time::timeout(WITHIN, call).await.ok()?.ok()?;
            let usage = usage(&writer.entry, reply.usage);
            let calls = reply.assistant.into_iter().filter_map(|part| match part {
                WorkModelPart::ToolCall(call) => Some(call),
                _ => None,
            });
            Some((usage, calls.collect()))
        });
    }

    /// What was known without a page is there. What the pages have put up
    /// meanwhile stays.
    pub(super) async fn put_up_what_is_known(
        &mut self,
        said: Option<(WorkUsage, Vec<WorkModelToolCall>)>,
    ) -> Result<()> {
        let Some((usage, calls)) = said else {
            self.trace(|| "what is known did not come".into());
            return Ok(());
        };
        self.log(Activity::Model(usage));
        for call in calls {
            let id = blocks::key(call.arguments["id"].as_str().unwrap_or_default());
            let waits = |p: &blocks::Planned| p.known && p.id == id && p.block == call.name;
            if !self.answer().planned().iter().any(waits) {
                continue;
            }
            let mut reply = conversation::Reply::default();
            let said = call.arguments.to_string();
            if let Ok(tool @ Tool::PutUp { .. }) = model::parse(call) {
                self.carry(tool, &mut reply).await?;
            }
            if reply.error {
                self.trace(|| format!("what is known was refused: {}", reply.body));
            } else {
                self.known.push(said);
            }
        }
        Ok(())
    }

    /// Lines that tell nothing of the one they stand at are left out.
    pub(super) async fn leave_idle_lines(&mut self, lines: &[String]) -> Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        for line in lines {
            self.state.answer.drop_line(line);
        }
        self.stand_card().await?;
        self.events.push(Event::Made);
        Ok(())
    }

    /// Somebody read it as they will and nothing stops them, so what only says
    /// that something is not known leaves the second line too. While anything
    /// of their way is open, every word of it stays.
    pub(super) async fn leave_what_is_unknown(&mut self) -> Result<()> {
        let words = what_is_known(&self.state.chat.page);
        if !self.has_made() || self.lacks_something() || words == self.state.chat.page {
            return Ok(());
        }
        self.show(&words).await
    }

    /// How much somebody can take as it stands: how many have a price and how
    /// many have none, and whether the one to take has one and is called by
    /// the name a page gives it. A kind of thing is called like that nowhere.
    fn can_take(&self) -> ([usize; 2], bool, bool) {
        let board = self.answer().board(false);
        let is_priced = |item: &blocks::Item| board.price(item).text().is_some();
        let all = self.answer().made().iter().flat_map(|made| made.items());
        let (priced, bare): (Vec<_>, Vec<_>) = all.partition(|item| is_priced(item.is()));
        let priced = [priced.len(), bare.len()];
        let Some((made, taken)) = self.choice() else {
            return (priced, false, false);
        };
        let at = match &made.what {
            blocks::What::Choose(choose) => Some(choose.taken),
            _ => taken,
        };
        let item = at.and_then(|at| made.items().get(at)).map(blocks::Item::is);
        let is_named = |item: &blocks::Item| {
            let pages = self.state.sources.iter().filter(|source| !source.entered);
            pages.clone().any(|page| page.says_name(&item.name))
        };
        (
            priced,
            item.is_some_and(is_priced),
            item.is_some_and(is_named),
        )
    }

    /// What was mended may say more and never less. Where a price is gone or
    /// a thing became a kind of thing, it stands again as it was. Tells which
    /// words belong over it then.
    pub(super) async fn keep_the_better(&mut self, text: &str) -> Result<Option<String>> {
        let Some((made, words)) = self.before.take() else {
            return Ok(None);
        };
        let now = self.answer().made().to_vec();
        let ([priced, bare], has_price, has_name) = self.can_take();
        self.state.answer.put_back(made);
        let ([had, were_bare], had_price, had_name) = self.can_take();
        let is_bare = priced < had && bare > were_bare || priced * 2 < had;
        let is_less = had_price && !has_price || had_name && !has_name || is_bare;
        if !is_less {
            let had = self.state.answer.made().to_vec();
            self.state.answer.put_back(now);
            self.state.answer.add_from(&had, &self.state.sources);
            self.stand_card().await?;
            self.events.push(Event::Made);
            let holds = |words: &str| self.made_up(words).is_empty();
            if !holds(text) && holds(&words) {
                return Ok(Some(words));
            }
            return Ok(self.keeps_its_sentence(&words, text));
        }
        self.trace(|| {
            format!(
                "what was mended holds less, so it stands as before: {priced} with a price and {bare} without, were {had} and {were_bare}; the one to take {has_price} {has_name}, was {had_price} {had_name}"
            )
        });
        self.stand_card().await?;
        self.events.push(Event::Made);
        Ok(Some(words))
    }

    /// Words written after a second look tend to answer whoever asked for it.
    /// Where the one to take is the same, the sentence that answered them
    /// stays, with what was found since under it.
    fn keeps_its_sentence(&mut self, words: &str, text: &str) -> Option<String> {
        let (had, under) = words.split_once('\n').unwrap_or((words, ""));
        let (now, since) = text.split_once('\n').unwrap_or((text, ""));
        let (made, _) = self.choice()?;
        let same = made.named_in(had).is_some() && made.named_in(had) == made.named_in(now);
        if !same || had == now || self.misses_the_choice(had).is_some() {
            return None;
        }
        let under = if since.trim().is_empty() {
            under
        } else {
            since
        };
        let words = format!("{had}\n{}", under.trim());
        self.made_up(&words).is_empty().then_some(words)
    }

    /// What is still to be done before they can act on it, said once.
    pub(super) fn repair(&self, read: &model::eyes::Read) -> Option<String> {
        // What they can ask on the way keeps nobody waiting.
        let stops = read.open.iter().filter(|open| open.stops);
        let open = stops.map(|open| match open.look.is_empty() {
            true => open.asks.clone(),
            false => format!("{} Look for: {}", open.asks, open.look),
        });
        let price = self.unpriced();
        let price = price.filter(|_| !read.open.iter().any(|open| is_about_money(&open.asks)));
        let open: Vec<String> = open.chain(price).chain(self.loose_reasons()).collect();
        if open.is_empty() {
            return None;
        }
        let list = open.iter().map(|one| format!("\n- {one}"));
        let idle = match read.idle.is_empty() {
            true => String::new(),
            false => format!(
                "\nThese lines tell them nothing. Give each what it says for this one and no other, or leave it out: {}.",
                read.idle.join("; ")
            ),
        };
        Some(format!(
            "Somebody read it as they will, and could not act on it yet. They would ask:{}{idle}\nSettle that now and nothing else: everything there is to look for in this one turn, and then the parts it changes once more, whole, with the same ids. Where what stands there is no thing one can take, other things take its place. What nobody says even then goes into half a sentence of your second line, for a price with the shop where they see it. Your words over it answer what they asked first, in one breath and about all of it, and not these questions.",
            list.collect::<String>()
        ))
    }

    /// What is wrong with the words over it, each of it told once.
    pub(super) fn wrong_words(&mut self, text: &str) -> Option<String> {
        if let Some(other) = self.other_language(text) {
            self.trace(|| "another language, told so".into());
            return Some(other);
        }
        if let Some(misses) = self.misses_the_choice(text).filter(|_| !self.headed) {
            self.headed = true;
            self.trace(|| "the sentence does not say which one, told so".into());
            return Some(misses);
        }
        let wrong = self.made_up(text);
        if wrong.is_empty() || std::mem::replace(&mut self.recounted, true) {
            return None;
        }
        self.trace(|| "figures over it stand nowhere, told so".into());
        Some(format!(
            "{} in your words stands in none of the parts and on no page. What the parts come to now: {}. Write your words again with the figures that stand there.",
            wrong.join(", "),
            self.sums(),
        ))
    }

    /// What is wrong with the sentence over a choice: it names the one to
    /// take and why it is theirs, and never what could not be found.
    fn misses_the_choice(&self, text: &str) -> Option<String> {
        let (made, taken) = self.choice()?;
        let item = match &made.what {
            blocks::What::Choose(choose) => choose.items.get(choose.taken)?.is(),
            blocks::What::Compare(compare) => compare.items.get(taken?)?,
            _ => return None,
        };
        let head = text.lines().next().unwrap_or_default();
        let wrong = made.named_in(head).is_none() || blocks::says_nothing(head);
        wrong.then(|| {
            format!(
                "The large sentence names the one you would take, {}, and why it is right for this person. What was not found never stands in it: that is half a sentence in the second line.",
                item.name
            )
        })
    }

    /// The sky over one of several places that are held against each other
    /// says something only beside that over the others. So it stands with
    /// them, and is no part of its own.
    fn with_sky(&self, name: &str, args: &Value) -> Option<Told> {
        let said = |of: &str| args[of].as_str().unwrap_or_default().trim().to_owned();
        let (place, from, to) = (said("place"), said("from"), said("to"));
        if name != "weather" || from.is_empty() || place.is_empty() {
            return None;
        }
        let mut all = self.answer().made().iter();
        let mut made = all.find(|made| made.holds_place(&place))?.clone();
        if !made.days_at(&from, &to) {
            return None;
        }
        let note = format!(
            "The sky over each of them stands in {} now, so it needs no part of its own.",
            made.id
        );
        Some(Told {
            made,
            notes: vec![note],
        })
    }

    /// The parts of the answers this one goes on from.
    fn made_before(&self) -> Vec<blocks::Made> {
        let said = self.state.sources.iter();
        let said = said.filter(|s| self.state.earlier.cards.contains(&s.card));
        let lines = said.flat_map(|s| s.text.lines());
        let parts = lines.filter(|line| line.starts_with('{'));
        parts
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Asks for what the app finds out by itself. A name leaves the browser
    /// only where a search with it might.
    fn find_out(&mut self, wants: Vec<Want>) {
        let wants: Vec<_> = wants
            .into_iter()
            .filter(|w| !self.answer().got().iter().any(|(had, _)| had == w))
            .filter(|w| !self.asked_for.contains(w))
            .collect();
        let (may, not): (Vec<_>, Vec<_>) = wants
            .into_iter()
            .partition(|w| !w.leaves() || self.may_leave(&w.told()).is_ok());
        for want in not {
            self.state.answer.take_in(want, Got::Nothing);
        }
        if may.is_empty() {
            return;
        }
        self.asked_for.extend(may.iter().cloned());
        let (host, key) = (self.host.clone(), self.key());
        self.work.known.spawn(async move {
            let got = host.know(key, may.clone()).await;
            let nothing = std::iter::repeat_with(|| Got::Nothing);
            let got = got.into_iter().chain(nothing);
            may.into_iter().zip(got).collect()
        });
    }

    pub(super) fn found_out(&mut self, all: Vec<(Want, Got)>) {
        let mut bare = vec![];
        for (want, got) in all {
            let is_shown = matches!(&got, Got::Thing(thing) if !thing.pictures.is_empty());
            if let Want::Thing { name, .. } = &want
                && !is_shown
            {
                bare.push(name.clone());
            }
            self.state.answer.take_in(want, got);
        }
        let bare_still: Vec<_> = { self.answer().got().iter() }
            .filter_map(|(want, got)| match (want, got) {
                (Want::Picture { name }, Got::Nothing) => Some(name.clone()),
                _ => None,
            })
            .collect();
        for name in bare_still {
            if let Some(url) = self.shown_on_its_site(&name) {
                let seen = Got::Seen(vec![Sight::Picture(url)]);
                self.state.answer.take_in(Want::Picture { name }, seen);
            }
        }
        // The one they are to look at first comes before the others.
        bare.sort_by_key(|name| !self.is_first(name));
        for name in bare {
            self.look_for(name);
        }
        self.map_the_places();
        self.events.push(Event::Made);
    }

    /// Where the places of a day are is seen beside it, without anybody asking
    /// for a map, and so is where the places are that they choose from and the
    /// one they have to reach. It needs to be known of two of them at least.
    fn map_the_places(&mut self) {
        let is_map = |what: &blocks::What| matches!(what, blocks::What::Map(_));
        let all = self.answer().made();
        if all.iter().any(|m| is_map(&m.what))
            || self.answer().planned().iter().any(|p| p.block == "map")
        {
            return;
        }
        let days = all.iter().find(|m| matches!(m.what, blocks::What::Days(_)));
        let reached = all.iter().find(|m| m.reach().is_some());
        let Some(of) = days.or(reached) else { return };
        let mut map = blocks::Made::map_of(&of.id);
        if let blocks::What::Map(map) = &mut map.what {
            map.items.extend(of.reach());
        }
        let places = self.answer().board(false).places(&map);
        if places.iter().filter(|place| place.at.is_some()).count() > 1 {
            let _ = self.state.answer.put_up(map);
        }
    }

    /// Whether this one stands large, before others it was chosen from.
    fn is_first(&self, name: &str) -> bool {
        let mut made = self.answer().made().iter();
        made.any(|made| match &made.what {
            blocks::What::Choose(choose) => {
                let first = choose.items.get(choose.taken);
                first.is_some_and(|item| item.is().name == name)
            }
            blocks::What::Thing(one) => one.item.is().name == name,
            _ => false,
        })
    }

    /// Looks for how a thing looks by its name, where it stands to be seen
    /// and nobody who knows of it has a picture. Each comes by itself. It is
    /// the person's own engine that is asked, so it is asked seldom, and the
    /// last time is for one that stands large.
    fn look_for(&mut self, name: String) {
        const MOST: usize = 3;
        if let Some(url) = self.shown_on_a_page(&name) {
            let seen = Got::Seen(vec![Sight::Picture(url)]);
            return self.state.answer.take_in(Want::Picture { name }, seen);
        }
        // The same one under another name was looked for before.
        let same = self
            .answer()
            .got()
            .iter()
            .find_map(|(want, got)| match want {
                Want::Picture { name: had } if blocks::same_model(had, &name) => Some(got),
                _ => None,
            });
        if let Some(Got::Seen(urls)) = same {
            let seen = Got::Seen(urls.clone());
            return self.state.answer.take_in(Want::Picture { name }, seen);
        }
        let stands = |made: &blocks::Made| {
            let is_seen = !matches!(made.what, blocks::What::Costs(_));
            is_seen && made.items().iter().any(|item| item.is().name == name)
        };
        let is_look = |want: &&Want| matches!(want, Want::Picture { .. });
        let had = self.asked_for.iter().filter(is_look).count();
        // What an engine shows of a program is what others wrote about it.
        let is_program = |item: &blocks::Item| {
            item.is().name == name && item.is().kind == Some(zephium_core::thing::Kind::Program)
        };
        let all = self.answer().made().iter().flat_map(|made| made.items());
        let looks = had < MOST - usize::from(!self.is_first(&name))
            && !all.clone().any(is_program)
            && self.answer().made().iter().any(stands)
            && !self.is_shown_by_a_page(&name);
        let want = Want::Picture { name };
        match looks {
            true => self.find_out(vec![want]),
            false => self.state.answer.take_in(want, Got::Nothing),
        }
    }

    /// What it came to in a few words, for wherever this work is only one of
    /// many: what is taken and what that costs. And where that can be seen.
    pub(super) fn came_to(&self) -> (Option<String>, Vec<ShownAt>) {
        const MOST: usize = 3;
        let board = self.answer().board(false);
        let mut made = self.answer().made().iter();
        let first = made.find(|made| !matches!(made.what, blocks::What::Control(_)));
        let item = first.and_then(|made| match &made.what {
            blocks::What::Choose(choose) => choose.items.get(choose.taken),
            blocks::What::Compare(compare) => compare.items.get(board.taken(made)?),
            blocks::What::Thing(one) => Some(&one.item),
            _ => None,
        });
        let Some(item) = item.map(blocks::Item::is) else {
            return (None, vec![]);
        };
        let price = board.price(item);
        let theirs = board.theirs(&price);
        let line = match theirs.as_deref().or(price.text()) {
            Some(price) => format!("{}, {}", item.name, super::super::regional(price)),
            None => item.name.clone(),
        };
        let page = |(url, _): &(String, String)| ShownAt {
            url: url.clone(),
            page: true,
        };
        let of = |url: &String, page| ShownAt {
            url: url.clone(),
            page,
        };
        let known = { board.thing(item).into_iter() }.flat_map(|thing| &thing.pictures);
        let seen = board.seen(item).iter().map(|sight| match sight {
            Sight::Picture(url) => of(url, false),
            Sight::On { page } => of(page, true),
        });
        let known = known.map(|url| of(url, false)).chain(seen);
        let pages = self.pages_of(&item.name).filter_map(|s| s.page.as_ref());
        let shows = pages.map(page).chain(known).take(MOST).collect();
        (Some(line), shows)
    }

    /// The pages with a picture that are about this thing and none beside it.
    fn pages_of(&self, name: &str) -> impl Iterator<Item = &Source> {
        let items = self.answer().made().iter().flat_map(|made| made.items());
        let others: Vec<_> = items.map(|item| item.is().name.clone()).collect();
        let name = name.to_owned();
        let is_other = move |title: &str| {
            let mut others = others.iter().filter(|other| !blocks::about(other, &name));
            others.any(|other| blocks::about(title, other)) || !blocks::about(title, &name)
        };
        let pages = self.state.sources.iter().filter(|s| s.pictured());
        pages.filter(move |s| s.page.as_ref().is_some_and(|(_, title)| !is_other(title)))
    }

    /// The picture that a page about just this one names as its own, or the
    /// one it stands beside on a page about several.
    fn shown_on_a_page(&self, name: &str) -> Option<String> {
        let own = self.pages_of(name).find_map(|page| page.picture.clone());
        own.or_else(|| self.shown_beside(name))
    }

    /// The picture that stands with what a page says of this one: one that
    /// says it shows it and none beside it, or the first under its heading.
    fn shown_beside(&self, name: &str) -> Option<String> {
        let items = self.answer().made().iter().flat_map(|made| made.items());
        let others = items.map(|item| item.is().name.as_str());
        let others: Vec<_> = others.filter(|other| !blocks::about(other, name)).collect();
        let is_it = |words: &str| {
            blocks::about(words, name) && !others.iter().any(|other| blocks::about(words, other))
        };
        let pages = self.state.sources.iter().filter(|source| !source.entered);
        let mut shown = pages.flat_map(|source| &source.shown);
        let says = shown.clone().find(|shown| is_it(&shown.says));
        let shown = says.or_else(|| shown.find(|shown| is_it(&shown.under)))?;
        Some(shown.url.clone())
    }

    /// The first picture on the page it has of itself, where nobody else has
    /// one of it.
    fn shown_on_its_site(&self, name: &str) -> Option<String> {
        let at = blocks::own_site(&self.state.sources, name)?;
        let shown = self.state.sources.get(at)?.shown.first()?;
        Some(shown.url.clone())
    }

    /// What was read since may show one that nobody could show before.
    fn look_again(&mut self) {
        let items = self.answer().made().iter().flat_map(|made| made.items());
        let board = self.answer().board(false);
        let unseen = items.map(blocks::Item::is).filter(|item| {
            let known = board.thing(item).is_some_and(|t| !t.pictures.is_empty());
            !known && board.seen(item).is_empty()
        });
        let unseen: Vec<_> = unseen.map(|item| item.name.clone()).collect();
        for name in unseen {
            if let Some(url) = self.shown_on_a_page(&name) {
                let seen = Got::Seen(vec![Sight::Picture(url)]);
                self.state.answer.take_in(Want::Picture { name }, seen);
            }
        }
    }

    /// What still does not hold once the work is over is not said.
    fn leave_loose_reasons(&mut self) {
        let board = self.answer().board(false);
        let all = self.answer().made().iter().flat_map(|made| {
            let loose = board.loose_reasons(made).into_iter();
            loose.map(|(item, _)| (made.id.clone(), item.name.clone()))
        });
        let all: Vec<_> = all.collect();
        for (block, name) in all {
            self.state.answer.unsay(&block, &name);
        }
    }

    /// Whether a page that is about this thing and none beside it shows it.
    fn is_shown_by_a_page(&self, name: &str) -> bool {
        self.pages_of(name).next().is_some()
    }

    /// Takes in what is still on its way, and goes on without the rest.
    pub(super) async fn all_found_out(&mut self) {
        let until = tokio::time::Instant::now() + REST;
        while let Ok(Some(all)) = tokio::time::timeout_at(until, self.work.known.join_next()).await
        {
            if let Ok(all) = all {
                self.found_out(all);
            }
        }
        self.state.answer.drop_loose_controls();
        self.state.answer.plan(vec![]);
        self.look_again();
        self.leave_loose_reasons();
        self.prefer_seen();
    }

    /// One that nobody can show does not stand large where another can be
    /// seen, unless the sentence over them is about it.
    fn prefer_seen(&mut self) {
        let (blocks, sources) = (self.answer().blocks(), &self.state.sources);
        let layout = answer::layout::Layout::of(blocks, sources, &self.state.request.words);
        let head = layout.head.unwrap_or_default();
        let board = self.answer().board(false);
        let is_seen = |item: &blocks::Item| {
            let known = board.thing(item).is_some_and(|t| !t.pictures.is_empty());
            known || !board.seen(item).is_empty() || self.is_shown_by_a_page(&item.name)
        };
        let has_price = |item: &blocks::Item| board.price(item) != blocks::Cell::None;
        let better = |made: &blocks::Made| {
            let blocks::What::Choose(choose) = &made.what else {
                return None;
            };
            let first = choose.items.get(choose.taken)?.is();
            if is_seen(first) || blocks::about(&head, &first.name) {
                return None;
            }
            let mut all = choose.items.iter().map(blocks::Item::is);
            let other = all.position(|item| is_seen(item) && has_price(item) >= has_price(first));
            Some((made.id.clone(), other?))
        };
        let better: Vec<_> = self.answer().made().iter().filter_map(better).collect();
        for (id, at) in better {
            self.state.answer.take(&id, at);
        }
    }

    /// What they speak, as far as they said it.
    pub(super) fn spoken(&self) -> Option<Spoken> {
        let said = self.state.corrections.iter().rev();
        let mut said = said.chain(std::iter::once(&self.state.request.words));
        let before = || {
            let mut asked = self.state.sources.iter().rev();
            asked.find_map(|s| {
                let at = s.text.rfind(ASKED)? + ASKED.len();
                spoken::language(s.text[at..].lines().next()?)
            })
        };
        let own = || sys_locale::get_locale().and_then(|l| spoken::of_locale(&l));
        said.find_map(|words| spoken::language(words))
            .or_else(before)
            .or_else(own)
    }

    /// What is wrong with words in another language than theirs. The pages
    /// are often in another one, and whoever read them goes on in it.
    pub(super) fn other_language(&mut self, words: &str) -> Option<String> {
        const MOST: u8 = 2;
        let is = spoken::language(words)?;
        let theirs = self.spoken().filter(|theirs| theirs.code != is.code)?;
        self.translated += 1;
        (self.translated <= MOST).then(|| {
            format!(
                "That is in {}, and they wrote in {}. Every word of yours in {}, also the names of facts; only names of things stay as their makers write them.",
                is.name, theirs.name, theirs.name
            )
        })
    }

    /// What it has before it after it read: what stands, and whose words it is
    /// to write in, for the pages are often in another language than theirs.
    pub(super) fn what_now(&self) -> String {
        let stands: Vec<_> = self.answer().made().iter().map(|m| &*m.id).collect();
        let stands = match stands.is_empty() {
            true => "Nothing stands on the canvas yet.".into(),
            false => format!("On the canvas stand: {}.", stands.join(", ")),
        };
        let still = self.answer().planned().iter();
        let still = still.map(|p| format!("{} ({}, “{}”)", p.id, p.block, p.title));
        let still: Vec<_> = still.collect();
        let still = match still.is_empty() {
            true => String::new(),
            false => format!(" They see places kept for: {}.", still.join(", ")),
        };
        let language = self.spoken().map_or(String::new(), |theirs| {
            format!(
                " They write in {}: so is every word of yours, whatever these pages are in.",
                theirs.name
            )
        });
        let now = match (self.looked >= self.rounds, self.before.is_some()) {
            (false, _) if self.has_open() => "Put up now, all in one turn, every part these pages give what it needs, and after them look for what is open and nothing else, each by itself, with of.",
            (false, _) => "Put up now, all in one turn, every part these pages give what it needs, and after them only the searches whose outcome would change one.",
            (true, false) => "You have looked as long as they wait, so look for nothing more. Put up now, all in one turn, every part that is still missing or comes out different with these pages, or if none does, write your words.",
            (true, true) => "Look for nothing more. Put up now, in one turn, the parts that come out different with these pages, whole and with the same ids, or if none does, write your words.",
        };
        let account = self.account();
        let known = match self.work.mind.is_empty() {
            true if self.known.is_empty() => String::new(),
            true => format!(
                " You put up what you know: {}. It stays, unless a page says otherwise.",
                self.known.join(", ")
            ),
            false => format!(
                " What you know is going up at this moment: {}. Leave it to that.",
                self.known_parts().join(", ")
            ),
        };
        format!("{stands}{still}{known}{account} {now}{language}")
    }

    /// The words over the blocks, and nothing beyond them.
    pub(super) fn over_blocks(&self, text: &str) -> String {
        // One that was told so and wrote a page all the same is cut to this.
        let long = self.shortened && text.len() > 700 && self.builds();
        match self.has_made() || long {
            true => self.as_one_calls_it(&without_the_canvas(&over(text), &self.state.words())),
            false => text.to_owned(),
        }
    }

    /// Without the numbers of models, where a thing has a name beside it.
    fn as_one_calls_it(&self, text: &str) -> String {
        let items = self.answer().made().iter().flat_map(|made| made.items());
        let codes = items.map(|item| blocks::called(&item.is().name).1);
        let codes: Vec<_> = codes.filter(|code| !code.is_empty()).collect();
        let (head, under) = text.split_once('\n').unwrap_or((text, ""));
        let mut short = head.to_owned();
        for code in &codes {
            short = short.replace(&format!(" ({code})"), "");
            short = short.replace(&format!(" {code}"), "");
        }
        // Two of one name are told apart by nothing else.
        let choice = self
            .answer()
            .made()
            .iter()
            .find(|made| made.items().len() > 1);
        let same = |made: &blocks::Made| made.named_in(&short) == made.named_in(head);
        let head = if choice.is_none_or(same) {
            &short
        } else {
            head
        };
        match under.is_empty() {
            true => head.to_owned(),
            false => format!("{head}\n{under}"),
        }
    }

    /// What each block comes to, for the writer.
    pub(super) fn sums(&self) -> String {
        let board = self.answer().board(false);
        let sums = self.answer().made().iter();
        let sums = sums.filter_map(|m| Some(format!("{}: {}", m.id, board.sum_of(m)?)));
        let sums: Vec<_> = sums.collect();
        match sums.is_empty() {
            true => "nothing adds up in them".into(),
            false => sums.join("; "),
        }
    }

    /// Figures over the blocks that neither stand in them nor on a page.
    pub(super) fn made_up(&self, text: &str) -> Vec<String> {
        made_up(
            self.answer(),
            &self.state.sources,
            &self.state.words(),
            text,
        )
    }
}

fn is_about_money(asks: &str) -> bool {
    let asks = asks.to_lowercase();
    ["price", "cost", "how much", "cena", "ile kosztuje"]
        .iter()
        .any(|word| asks.contains(word))
}

/// The sentence over the parts and what is said under it, out of all that
/// was written for it.
pub(super) fn over(text: &str) -> String {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let taken = lines.clone().find(|l| l.starts_with("by:"));
    let mut lines = lines
        .by_ref()
        .filter(|l| !l.starts_with("by:") && !l.starts_with(['|', '`', '>', '!', '-', '*']));
    let Some(first) = lines.next() else {
        return String::new();
    };
    let head = first.trim_start_matches('#').trim();
    let (head, rest) = match first.starts_with('#') {
        true => (head, ""),
        // It forgot to say which one is the sentence.
        false => sentence(head),
    };
    let mut out = format!("# {}", within(head, HEAD));
    let under = lines.find(|l| !l.starts_with('#')).unwrap_or(rest);
    if !under.is_empty() {
        out.push_str("\n\n");
        out.push_str(&within(under, WHY));
    }
    if let Some(taken) = taken {
        out.push_str("\n\n");
        out.push_str(taken);
    }
    out
}

/// What is said under the sentence, without what could not be found out. A
/// whole sentence goes or none of it, and where it is not certain that it is a
/// whole one it stays.
fn what_is_known(words: &str) -> String {
    let under = |line: &str| -> String {
        let all: Vec<&str> = line.split_inclusive(". ").collect();
        // "approx. 30 cm" and "St. Mary" end none.
        let ends = |n: usize| {
            let last = all[n].trim_end().trim_end_matches('.');
            let last = last.rsplit(|c: char| !c.is_alphanumeric()).next();
            let next = all.get(n + 1).and_then(|next| next.chars().next());
            last.is_some_and(|word| word.chars().count() > 3)
                && next.is_none_or(|c| c.is_alphabetic() && !c.is_lowercase())
        };
        let stays = |n: &usize| {
            let is_whole = (*n == 0 || ends(n - 1)) && ends(*n);
            !is_whole || !blocks::says_nothing(all[*n])
        };
        let kept: String = (0..all.len()).filter(stays).map(|n| all[n]).collect();
        kept.trim_end().to_owned()
    };
    let line = |line: &str| match line.starts_with('#') || line.starts_with("by:") {
        true => line.to_owned(),
        false => under(line),
    };
    let lines: Vec<_> = words.lines().map(line).collect();
    lines.join("\n").trim_end().to_owned()
}

/// Nobody speaks of what the answer stands on: "the canvas shows both".
fn without_the_canvas(text: &str, asked: &str) -> String {
    const IT: [&str; 4] = ["canvas", "leinwand", "płótn", "полотн"];
    let speaks = |text: &str| {
        let text = text.to_lowercase();
        IT.iter().any(|it| text.contains(it))
    };
    if speaks(asked) || !speaks(text) {
        return text.to_owned();
    }
    let line = |line: &str| {
        if line.starts_with('#') {
            return line.to_owned();
        }
        let sentences = line.split_inclusive(". ").filter(|s| !speaks(s));
        sentences.collect::<String>().trim_end().to_owned()
    };
    text.lines()
        .map(line)
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_owned()
}

/// Figures over the parts that neither stand in them nor on a page.
pub(super) fn made_up(answer: &Answer, sources: &[Source], words: &str, text: &str) -> Vec<String> {
    let shown = answer.board(false).says();
    let plain = [plainly(&shown), plainly(words)];
    let said = |figure: &str| {
        let alone = plainly(figure);
        let there = |all: &String| {
            all.split_whitespace()
                .any(|w| figures_of(w) == figures_of(&alone))
        };
        (!figures_of(&alone).is_empty() && plain.iter().any(there))
            || contains_value(&shown, figure)
            || contains_value(words, figure)
            || (sources.iter()).any(|s| contains_value(&s.text, figure))
    };
    let line = text.lines().filter(|l| !l.starts_with("by:"));
    let parts = line.flat_map(|l| l.split_whitespace());
    let figure = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric() && !"€$£%°".contains(c));
        // One or two of something is counted at a glance.
        (w.chars().filter(char::is_ascii_digit).count() > 1).then(|| w.to_owned())
    };
    let mut out: Vec<_> = parts.filter_map(figure).filter(|f| !said(f)).collect();
    out.dedup();
    out
}

/// Without what only sets the thousands apart: "1,500 zł" and "1 500" are
/// both "1500".
fn plainly(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let digit = |at: usize| all.get(at).is_some_and(char::is_ascii_digit);
    let apart = |at: usize| {
        matches!(all[at], ',' | '.' | ' ' | '\u{a0}' | '\u{202f}' | '\'')
            && at > 0
            && digit(at - 1)
            && (1..=3).all(|n| digit(at + n))
            && !digit(at + 4)
    };
    let kept = (0..all.len()).filter(|at| !apart(*at));
    kept.map(|at| all[at]).collect()
}

fn figures_of(word: &str) -> String {
    let figure = |c: &char| c.is_ascii_digit() || matches!(c, '.' | ',');
    let figures: String = word.chars().filter(figure).collect();
    figures.trim_matches(['.', ',']).to_owned()
}

/// The first sentence, and what follows it.
fn sentence(text: &str) -> (&str, &str) {
    let end = text
        .match_indices(['.', '!', '?'])
        .map(|(at, _)| at + 1)
        .find(|at| text[*at..].starts_with(' '));
    match end {
        Some(at) => (text[..at].trim_end_matches('.'), text[at..].trim()),
        None => (text, ""),
    }
}

/// As many whole sentences as fit, or the first one cut at a word.
fn within(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let cut = truncate(text, most).0;
    let whole = cut.rmatch_indices(['.', '!', '?']).find(|(at, _)| {
        let next = text[at + 1..].chars().next();
        next.is_none_or(char::is_whitespace)
    });
    match whole {
        Some((at, _)) if at > most / 3 => cut[..=at].to_owned(),
        _ => format!("{}…", &cut[..cut.rfind(' ').unwrap_or(cut.len())]),
    }
}

#[test]
fn what_could_not_be_found_is_not_said() {
    for (said, known) in [
        ("It takes six minutes; the walks remain unresolved.", ""),
        (
            "The shop has it, but its depth is not stated. It opens softly.",
            "It opens softly.",
        ),
        ("Opening hours are not known.", ""),
        ("It is not loud.", "It is not loud."),
        // Whether that is a whole sentence can't be told.
        (
            "It is approx. 30 cm deep, which is not confirmed.",
            "It is approx. 30 cm deep, which is not confirmed.",
        ),
        (
            "# It is not known\n\nNor is that known.",
            "# It is not known\n\nNor is that known.",
        ),
        (
            "# Take it\n\nIts noise is not stated.\n\nby: Price",
            "# Take it\n\n\n\nby: Price",
        ),
    ] {
        assert_eq!(what_is_known(said), known);
    }
    // And never as it is written: what is open has to be seen.
    let said = "# Take it\n\nThe shop has it, but its depth is not stated.";
    assert_eq!(over(said), said);
}
