use super::*;

impl Session {
    fn section_rank(&self, job: &Job) -> Option<(bool, bool)> {
        let Work::Section(i, key) = &job.work else {
            return None;
        };
        let state = self.sites.get(*i)?.as_ref()?;
        if self.cfg.sections == Sections::All {
            return state
                .eager
                .iter()
                .find(|e| e.key.page_match() == *key)
                .map(|e| e.priority);
        }
        let place = state.place.as_ref()?;
        let entry = place.sections.iter().find(|e| e.key.page_match() == *key)?;
        Some(place.read_priority(entry))
    }
    pub(super) fn schedule(&mut self, out: &mut Vec<Effect>) {
        if self.elapsed >= self.cfg.elapsed {
            self.budget(Budget::Elapsed);
            self.finish(out);
            return;
        }
        if self.elapsed >= self.cfg.last_start && !self.queue.is_empty() {
            self.budget(Budget::LastStart);
            for job in std::mem::take(&mut self.queue) {
                self.set_read(
                    &job,
                    ReadState::Skipped {
                        budget: Budget::LastStart,
                    },
                    out,
                );
            }
        }
        loop {
            if self.queue.is_empty()
                && self.pending.is_empty()
                && self.elapsed < self.cfg.last_start
            {
                self.next_sitemap();
            }
            let jobs: Vec<_> = self
                .pending
                .values()
                .filter_map(|p| match p {
                    Pending::Job(j) => Some(j),
                    _ => None,
                })
                .collect();
            if self.queue.is_empty()
                || !jobs.is_empty() && jobs.len() >= self.cfg.concurrent as usize
            {
                break;
            }
            let reserved: u64 = self.reserved.values().copied().map(u64::from).sum();
            let received = self.received_bytes();
            if received < self.cfg.total_bytes
                && received.saturating_add(reserved) >= self.cfg.total_bytes
            {
                break;
            }
            let active: Vec<_> = jobs
                .iter()
                .map(|j| (origin(&j.url), j.work == Work::Robots))
                .collect();
            let priority = self
                .queue
                .iter()
                .filter_map(|job| self.section_rank(job))
                .min();
            let priority_group = |j: &Job| match j.work {
                Work::Robots => 0,
                Work::Glance(_) => 1,
                _ => 2,
            };
            self.queue.make_contiguous().sort_by_key(priority_group);
            let group = self.queue.front().map(priority_group);
            if let Some(next) = group
                && jobs.iter().any(|j| priority_group(j) < next)
            {
                break;
            }
            let mut progressed = false;
            for _ in 0..self.queue.len() {
                let Some(job) = self.queue.pop_front() else {
                    break;
                };
                if Some(priority_group(&job)) != group {
                    self.queue.push_back(job);
                    continue;
                }
                if self
                    .section_rank(&job)
                    .zip(priority)
                    .is_some_and(|(rank, best)| rank > best)
                {
                    self.queue.push_back(job);
                    continue;
                }
                let host = origin(&job.url);
                let hostname = job.url.host_str().unwrap_or_default();
                let phase = job.work.phase();
                let landing_policy = job.work == Work::Robots;
                if landing_policy && self.robots.contains_key(&host) {
                    self.resolve_landings(&host, out);
                    progressed = true;
                    continue;
                }
                if self.stopped_hosts.contains(hostname) {
                    self.set_read(
                        &job,
                        ReadState::Refused {
                            failure: Failure::Backoff,
                        },
                        out,
                    );
                    self.refused(phase, Failure::Backoff);
                    progressed = true;
                    continue;
                }
                let blocked = if received >= self.cfg.total_bytes {
                    Some(Budget::TotalBytes)
                } else if self.started >= self.cfg.fetches {
                    Some(Budget::Fetches)
                } else if self.hosts.get(hostname).copied().unwrap_or_default()
                    >= self.cfg.host_fetches
                {
                    Some(Budget::HostFetches)
                } else if self.cfg.concurrent == 0 {
                    Some(Budget::Concurrent)
                } else if self.cfg.host_concurrent == 0 {
                    Some(Budget::HostConcurrent)
                } else if self.cfg.timeout.is_zero() {
                    Some(Budget::Timeout)
                } else if self.cfg.bytes(job.work.expect()) == 0 {
                    Some(job.work.expect().budget())
                } else if matches!(job.work, Work::Section(..))
                    && self.sections >= self.cfg.section_pages
                {
                    Some(Budget::SectionPages)
                } else {
                    None
                };
                if let Some(b) = blocked {
                    self.set_read(&job, ReadState::Skipped { budget: b }, out);
                    self.budget(b);
                    self.refused(phase, Failure::Limit);
                    progressed = true;
                    continue;
                }
                let busy = self
                    .pending
                    .values()
                    .filter(|p| matches!(p,Pending::Job(j) if j.url.host_str()==job.url.host_str()))
                    .count();
                if busy >= self.cfg.host_concurrent as usize {
                    self.queue.push_back(job);
                    continue;
                }
                if landing_policy {
                    if active.iter().any(|(h, robots)| h == &host && *robots) {
                        self.queue.push_back(job);
                        continue;
                    }
                    self.start_job(job, out);
                    progressed = true;
                    break;
                }
                if let Some(policy) = self.robots.get(&host) {
                    if !policy.allows(&job.url[Position::BeforePath..Position::AfterQuery]) {
                        self.set_read(
                            &job,
                            ReadState::Refused {
                                failure: Failure::Robots,
                            },
                            out,
                        );
                        self.refused(phase, Failure::Robots);
                        if let Some(i) = job.work.side().filter(|_| self.opening.is_none()) {
                            if let Some(s) = self.sites[i].as_mut() {
                                s.denied = true;
                                if !matches!(
                                    self.robots.get(&host).map(|r| r.outcome),
                                    Some(RobotsOutcome::Parsed | RobotsOutcome::Missing)
                                ) {
                                    s.clean = false;
                                }
                            }
                            self.rebuild(i, out);
                        }
                        progressed = true;
                        continue;
                    }
                } else {
                    if active.iter().any(|(h, robots)| h == &host && *robots) {
                        self.queue.push_back(job);
                        continue;
                    }
                    if self.cfg.text_bytes == 0 {
                        self.set_read(
                            &job,
                            ReadState::Skipped {
                                budget: Budget::TextBytes,
                            },
                            out,
                        );
                        self.budget(Budget::TextBytes);
                        self.refused(phase, Failure::Limit);
                        progressed = true;
                        continue;
                    }
                    let Ok(url) = job.url.join("/robots.txt") else {
                        self.refused(phase, Failure::Unreadable);
                        progressed = true;
                        continue;
                    };
                    self.queue.push_front(job);
                    self.start_job(
                        Job {
                            work: Work::Robots,
                            url,
                        },
                        out,
                    );
                    progressed = true;
                    break;
                }
                self.start_job(job, out);
                progressed = true;
                break;
            }
            if !progressed {
                break;
            }
        }
        if self.pending.is_empty() && self.queue.is_empty() {
            self.finish(out);
        }
    }
    pub(super) fn set_read(&mut self, job: &Job, read: ReadState, out: &mut Vec<Effect>) {
        if job.work == Work::Robots {
            self.resolve_landings(&origin(&job.url), out);
            return;
        }
        if let Some(open) = &mut self.opening {
            if matches!(job.work, Work::Section(..)) {
                let failure = match read {
                    ReadState::Refused { failure } => failure,
                    ReadState::Skipped {
                        budget: Budget::Elapsed,
                    } => Failure::Timeout,
                    _ => Failure::Limit,
                };
                let place = &mut open.held.payload.place;
                place.sections[open.index].read = Some(match read {
                    ReadState::Skipped { budget } if budget != Budget::Elapsed => read,
                    _ => ReadState::Refused { failure },
                });
                place.notes.robots_disallowed |= failure == Failure::Robots;
                place.notes.truncated |= failure == Failure::Limit;
                self.stats
                    .places
                    .entry(open.slot)
                    .or_default()
                    .section_page_truncated |= read
                    == ReadState::Refused {
                        failure: Failure::Limit,
                    };
                open.clean &= matches!(failure, Failure::Missing | Failure::Client);
            }
            return;
        }
        match &job.work {
            Work::Glance(i) => {
                if self.stale_glances & (1 << i) != 0 {
                    return;
                }
                let failure = match read {
                    ReadState::Refused { failure } => failure,
                    ReadState::Skipped {
                        budget: Budget::Elapsed,
                    } => Failure::Timeout,
                    _ => Failure::Limit,
                };
                self.emit(
                    MapEvent::GlanceFailed {
                        id: self.destinations[*i].id.clone(),
                        failure,
                    },
                    out,
                );
            }
            Work::Section(i, key) => {
                if let Some(s) = &mut self.sites[*i] {
                    s.reads.insert(key.clone(), read);
                }
                self.rebuild(*i, out);
            }
            Work::Entry(i) => {
                if let Some(s) = &mut self.sites[*i] {
                    s.entry_failure = match read {
                        ReadState::Refused { failure } => Some(failure),
                        ReadState::Skipped { .. } => Some(Failure::Limit),
                        _ => None,
                    };
                }
            }
            Work::Anonymous(i, _) if self.unseeded[*i].is_some() => {
                let failure = match read {
                    ReadState::Refused { failure } => failure,
                    _ => Failure::Limit,
                };
                self.unseeded[*i] = Some(Unseeded::Failed(failure));
            }
            _ => {}
        }
    }
    fn start_job(&mut self, job: Job, out: &mut Vec<Effect>) {
        let id = self.id();
        let url = job.url.clone();
        let expect = job.work.expect();
        self.started += 1;
        *self
            .hosts
            .entry(url.host_str().unwrap_or_default().to_owned())
            .or_default() += 1;
        self.counts(job.work.phase()).started += 1;
        if matches!(job.work, Work::Section(..)) {
            self.sections += 1;
        }
        let effect = if matches!(job.work, Work::Render(_)) {
            Effect::Render { id, url }
        } else {
            let reserved: u64 = self.reserved.values().copied().map(u64::from).sum();
            let remaining = self
                .cfg
                .total_bytes
                .saturating_sub(self.received_bytes())
                .saturating_sub(reserved);
            let max_bytes = u64::from(job.work.byte_cap(&self.cfg)).min(remaining) as u32;
            self.reserved.insert(id, max_bytes);
            let timeout = self
                .cfg
                .timeout
                .min(self.cfg.elapsed.saturating_sub(self.elapsed));
            if let Work::Anonymous(_, query) = &job.work {
                Effect::ReadResultsAnonymously {
                    id,
                    query: query.clone(),
                    url,
                    max_bytes,
                    timeout,
                }
            } else {
                Effect::Fetch {
                    id,
                    expect,
                    max_bytes,
                    url,
                    timeout,
                }
            }
        };
        self.pending.insert(id, Pending::Job(job));
        out.push(effect);
    }
    pub(super) fn receive(
        &mut self,
        job: Job,
        result: Result<FetchResult, Failure>,
        out: &mut Vec<Effect>,
    ) {
        let phase = job.work.phase();
        let expect = job.work.expect();
        if matches!(result, Err(Failure::Backoff)) {
            self.stopped_hosts
                .insert(job.url.host_str().unwrap_or_default().to_owned());
        }
        let count = self.counts(phase);
        count.completed += 1;
        if let Ok(r) = &result {
            count.bytes = count.bytes.saturating_add(r.bytes.len() as u64);
        }
        let result = result.and_then(|mut r| {
            let cap = job.work.byte_cap(&self.cfg) as usize;
            if matches!(
                job.work,
                Work::Robots | Work::Sitemap(_) | Work::Glance(_) | Work::Stranger
            ) {
                if r.bytes.len() > cap {
                    r.bytes.truncate(cap);
                    r.truncated = true;
                }
            } else if r.bytes.len() > cap || r.truncated {
                self.budget(expect.budget());
                return Err(Failure::Limit);
            }
            if !r.media(expect) {
                return Err(Failure::ContentType);
            }
            if let Work::Section(i, ref key) = job.work {
                let place_key = if let Some(open) = &self.opening {
                    Some(&open.held.place().key)
                } else {
                    self.sites[i]
                        .as_ref()
                        .map(|s| s.place.as_ref().map_or(&s.seed.site, |p| &p.key))
                };
                let other_tenant = place_key.is_some_and(|place| {
                    place.tenant.is_some()
                        && PlaceKey::from_url(&r.final_url).as_ref() != Some(place)
                });
                if other_tenant || SiteKey::from_url(&job.url) != SiteKey::from_url(&r.final_url) {
                    if let Some(open) = &mut self.opening {
                        open.held.payload.place.sections[open.index].off_site = true;
                        if let Ok(landing) = PageKey::from_url(&r.final_url) {
                            let mut updated = open.held.clone();
                            let entry = &mut updated.payload.place.sections[open.index];
                            entry.key = landing;
                            entry.localized = false;
                            entry.locator = Locator::default();
                            if let Some(updated) = updated.bounded() {
                                open.held = updated;
                            }
                        }
                    } else if let Some((s, landing)) = self.sites[i]
                        .as_mut()
                        .zip(PageKey::from_url(&r.final_url).ok())
                    {
                        s.external.insert(key.clone(), landing);
                    }
                    return Err(Failure::External);
                }
            }
            if PageKey::from_url(&r.final_url).is_err()
                || SiteKey::from_url(&job.url).is_none()
                || SiteKey::from_url(&r.final_url) != SiteKey::from_url(&job.url)
            {
                return Err(Failure::External);
            }
            if job.work == Work::Robots && !r.final_url.path().ends_with("/robots.txt") {
                return Err(Failure::External);
            }
            Ok(r)
        });
        if job.work == Work::Robots {
            let landing = result.as_ref().ok().and_then(|r| {
                let landing = origin(&r.final_url);
                (r.final_url.as_str().strip_prefix(landing.as_str()) == Some("/robots.txt"))
                    .then_some(landing)
            });
            let host = origin(&job.url);
            let received = self.received_bytes();
            let over_budget = self.landings.contains_key(&host)
                && (received > self.cfg.total_bytes
                    || received == self.cfg.total_bytes
                        && result.as_ref().is_ok_and(|r| r.truncated));
            let policy = match result {
                Ok(_) if over_budget => {
                    self.budget(Budget::TotalBytes);
                    self.refused(phase, Failure::Limit);
                    Robots::limited()
                }
                Ok(r) => Robots::from_sample(&r.bytes, r.truncated),
                Err(f) => {
                    self.refused(phase, f);
                    if f == Failure::Limit {
                        Robots::limited()
                    } else {
                        Robots::unavailable(matches!(f, Failure::Missing | Failure::Client))
                    }
                }
            };
            *self.stats.robots.entry(policy.outcome).or_default() += 1;
            if let Some(open) = &mut self.opening {
                let truncated = policy.truncated || policy.outcome == RobotsOutcome::Limit;
                open.held.payload.place.notes.truncated |= truncated;
                self.stats
                    .places
                    .entry(open.slot)
                    .or_default()
                    .robots_truncated |= truncated;
            }
            if let Some(landing) = landing {
                self.robots
                    .entry(landing.clone())
                    .or_insert_with(|| policy.clone());
                if landing != host {
                    self.resolve_landings(&landing, out);
                }
            }
            if let Some(cache) = &self.destination_cache
                && matches!(
                    policy.outcome,
                    RobotsOutcome::Parsed | RobotsOutcome::Missing
                )
                && !policy.truncated
            {
                cache.remember_robots(&host, self.cfg.now, &policy);
            }
            self.robots.insert(host.clone(), policy);
            self.resolve_landings(&host, out);
            return;
        }
        let Ok(r) = result else {
            self.settle(job, result, out);
            return;
        };
        let host = origin(&r.final_url);
        if self.robots.contains_key(&host) {
            self.accept_landing(job, r, out);
            return;
        }
        let Ok(url) = r.final_url.join("/robots.txt") else {
            self.settle(job, Err(Failure::Robots), out);
            return;
        };
        let in_flight = self.pending.values().any(|p| {
            matches!(p, Pending::Job(j) if j.work == Work::Robots && j.url.origin() == url.origin())
        });
        let waiting = self.landings.entry(host).or_default();
        if waiting.is_empty() && !in_flight {
            self.queue.push_front(Job {
                work: Work::Robots,
                url,
            });
        }
        waiting.push((job, r));
    }

    fn received_bytes(&self) -> u64 {
        self.stats
            .phases
            .values()
            .fold(0, |sum, phase| sum.saturating_add(phase.bytes))
    }

    fn resolve_landings(&mut self, host: &str, out: &mut Vec<Effect>) {
        for (job, result) in self.landings.remove(host).into_iter().flatten() {
            self.accept_landing(job, result, out);
        }
    }

    fn accept_landing(&mut self, job: Job, r: FetchResult, out: &mut Vec<Effect>) {
        let allowed = self
            .robots
            .get(&origin(&r.final_url))
            .is_some_and(|policy| {
                policy.allows(&r.final_url[Position::BeforePath..Position::AfterQuery])
            });
        self.settle(job, if allowed { Ok(r) } else { Err(Failure::Robots) }, out);
    }

    fn settle(&mut self, job: Job, result: Result<FetchResult, Failure>, out: &mut Vec<Effect>) {
        let phase = job.work.phase();
        let side = job.work.side();
        let applied = result.and_then(|r| self.apply(job.clone(), r, out));
        if let Err(f) = applied {
            self.set_read(&job, ReadState::Refused { failure: f }, out);
            self.refused(phase, f);
            if let Some(i) = side.filter(|_| self.opening.is_none()) {
                if let Some(s) = self.sites[i].as_mut() {
                    if f == Failure::Limit {
                        s.cut.insert(phase);
                    }
                    s.denied |= f == Failure::Robots;
                    s.clean &= matches!(f, Failure::Missing | Failure::Client);
                }
                self.rebuild(i, out);
            }
        }
    }
    fn apply(&mut self, job: Job, r: FetchResult, out: &mut Vec<Effect>) -> Result<(), Failure> {
        match job.work {
            Work::Entry(i) => {
                self.entry(i, html(&r, DocLimits::SITE_PAGE)?, out);
            }
            Work::Section(i, key) => {
                let doc = html(&r, DocLimits::SITE_PAGE)?;
                if let Some(wall) = site::access_wall(&doc) {
                    self.stats.walls += 1;
                    return Err(wall.into());
                }
                if let Some(open) = &mut self.opening {
                    let (mut place, mut detail) = site::enrich_held(
                        open.held.place().clone(),
                        open.index,
                        &doc,
                        site::MAX_CHILDREN,
                    );
                    place.check_ids().map_err(|_| Failure::Unreadable)?;
                    place.sections[open.index].read = Some(ReadState::Read);
                    let mut updated = open.held.clone();
                    updated.payload.place = place;
                    if let Some(memo) = &mut updated.memo
                        && let Some(index) = memo
                            .payload
                            .place
                            .sections
                            .iter()
                            .position(|e| e.id == open.held.place().sections[open.index].id)
                    {
                        let occupied = memo
                            .payload
                            .place
                            .sections
                            .iter()
                            .enumerate()
                            .filter(|(other, _)| *other != index)
                            .map(|(_, entry)| entry.children.len())
                            .sum::<usize>();
                        let cap = site::MAX_CHILDREN
                            .min(site::MAX_PLACE_CHILDREN.saturating_sub(occupied));
                        let (place, _) =
                            site::enrich_held(memo.payload.place.clone(), index, &doc, cap);
                        if place.check_ids().is_ok() {
                            memo.payload.place = place;
                        }
                    }
                    open.held = updated.bounded().ok_or(Failure::Limit)?;
                    detail.robots_truncated = self
                        .stats
                        .places
                        .get(&open.slot)
                        .is_some_and(|prior| prior.robots_truncated);
                    self.stats.places.insert(open.slot, detail);
                    return Ok(());
                }
                if let Some(s) = self.sites[i].as_mut() {
                    s.reads.insert(key, ReadState::Read);
                    s.pages.insert(
                        PageKey::from_url(&job.url).map_err(|_| Failure::Unreadable)?,
                        doc,
                    );
                }
                self.rebuild(i, out);
                self.plan_sections(i);
            }
            Work::Glance(i) => {
                if self.spread.is_some() && !crate::spread::public(&r.final_url) {
                    return Err(Failure::External);
                }
                let doc = html(&r, DocLimits::GLANCE)?;
                if let Some(wall) = site::access_wall(&doc) {
                    return Err(wall.into());
                }
                let glance = glance::glance_at(&doc, self.cfg.now);
                if !glance.has_content() {
                    return Err(Failure::Unreadable);
                }
                if let Some(cache) = &self.destination_cache {
                    cache.remember_glance(&self.destinations[i].id, self.cfg.now, &glance);
                }
                self.glanced(i, glance, out);
            }
            Work::Passage(pos) => {
                let doc = html(&r, DocLimits::ARTICLE)?;
                if let Some(wall) = site::access_wall(&doc) {
                    self.stats.walls += 1;
                    return Err(wall.into());
                }
                self.articles.insert(pos, doc);
                if self.sites.iter().all(Option::is_none) {
                    self.update_passages(out);
                }
            }
            Work::Llms(i) => {
                let text = String::from_utf8(r.bytes).map_err(|_| Failure::Unreadable)?;
                if let Some(s) = self.sites[i].as_mut() {
                    s.llms = Some(text);
                }
                self.rebuild(i, out);
                self.plan_sections(i);
            }
            Work::Sitemap(i) => {
                let entry = self.sites[i]
                    .as_ref()
                    .and_then(|s| s.doc.as_ref())
                    .ok_or(Failure::Unreadable)?
                    .page();
                let map = Sitemap::parse_sample(&r.bytes, &r.final_url, r.truncated, entry)
                    .map_err(|e| match e {
                        site::XmlError::Limit => Failure::Limit,
                        site::XmlError::Malformed => Failure::Unreadable,
                    })?;
                let key = PageKey::from_url(&r.final_url).map_err(|_| Failure::Unreadable)?;
                if let Some(s) = self.sites[i].as_mut() {
                    s.maps.insert(key, map);
                }
                self.rebuild(i, out);
                self.plan_sections(i);
            }
            Work::Stranger => {
                let doc = html(&r, DocLimits::ARTICLE)?;
                if let Some(wall) = site::access_wall(&doc) {
                    return Err(wall.into());
                }
                self.strangers_page(&doc, out)?;
            }
            Work::Anonymous(i, query) => {
                if r.final_url != job.url {
                    return Err(Failure::External);
                }
                let doc = html(&r, DocLimits::RESULTS)?;
                let seed = Self::side_seed(self.anonymous_engine(), &doc, &query)?;
                self.lookup(i, seed, out);
            }
            Work::Render(_) | Work::Robots => {}
        }
        Ok(())
    }
}
fn html(r: &FetchResult, limits: DocLimits) -> Result<Doc, Failure> {
    Doc::from_html(&r.final_url, &r.bytes, r.charset.as_deref(), limits)
        .map_err(|_| Failure::Unreadable)
}
