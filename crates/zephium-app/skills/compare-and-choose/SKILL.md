---
name: compare-and-choose
description: Compare products, services, places or options and recommend one: from a store, a list the person gives, or what is best for a need.
tools: [start_part, web_search, create, revise, finish]
---
# Compare and choose

## Gather
- Look before you ask. A budget or preference the request leaves open is answered by the result: show the range, recommend for the stated need, and say in the reply what a different budget would change.
- Products from a named store: one browser part on that store with `search` {query} (the words a person would type in the store's search) and records for name, price, rating, url, up to three image_url fields, and the details that tell candidates apart for this need as the listing shows them (condition, the key spec such as VRAM, size or capacity). The helper starts on the store's results page; the product page is the source of prices and photos, and search snippets never stand in for a displayed price.
- Options the person names on different sites: one browser part per site only when prices and photos are needed there.
- Services, providers or tools: read each option's own pricing page yourself with web_fetch by its plain address (https://vercel.com/pricing, https://www.hetzner.com/cloud), all in one turn; search only for an option whose pricing page you cannot name, and never a part per option.
- Providers for a design already on the canvas: follow system-design's "Comparing providers".

## Result
- A follow-up extends the current result with revise. Keep the earlier entries, field definitions and source keys. Fill the same fields for the addition, cite its claims, and update the verdict. Put missing evidence in one line of the reply.
- Shopping offers or places: **picks** of the candidates (three to six), each with its own photo or logo, price as shown, up to four facts that differ between them (condition first when offers differ in it), the why line, and one recommended when your sources support it. A damaged or parts-only offer is not a candidate for a working need: leave it out of the picks and, if it is notably cheap, say so in one sentence of the reply. Keep to the person's budget when they gave one; at most one pick above it, named as the stretch.
- Software shortlists, services and providers: one **sheet** (a later fix revises it; never a second sheet) and no picks. Its columns are what the person would pay and get for the need: the entry price of the plan that fits it (money, with its unit as the pricing page shows it, "$20/month"), the limits that decide it, and at most one short column on fit. Each row cites the page supporting its claims. For a shortlist compare capabilities, supported platforms and limits from the product pages. For a team price, show the seat count, billing interval and calculated team total alongside the observed rate.
- For a specification comparison, use one **sheet**. Use the finding’s matching photo for entity.image and its maker’s site for entity.logo_host. Include observed prices with currency and basis. With three or more contenders, plot the deciding comparable number when values differ.
- In every **sheet**, no sentences in cells. A typed cell holds only its type: a value the page shows as absent is no in a yes_no cell, and in a text cell it is written that way ("No free tier"), as is a detail of what the row lacks (its free-tier limits). A cell stays empty only when the value is unknown. Never read or search further to prove an absence.
- The **reply** names the pick and the reason in one sentence, with the price as a figure, and cites the pages it rests on (reply_sources: the keys of the pricing pages the sheet rows cite, or with picks only, the pages behind the picks). A recommendation your sources do not support is worded as your judgment for the stated need ("For this workload I'd start with…"), never as a finding.
- Keep one comparison per purpose. In finish.followups, offer a concrete next step for the recommended choice.
