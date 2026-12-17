---
name: pricing-research
description: Research how competitors price a kind of product (plans, price points, free tiers, what each plan unlocks) and recommend a price for the person's own product.
tools: [web_search, web_fetch, create, revise, finish]
---
# Pricing research

## Gather
- The competitors the request names, else the five or six that matter, found with one web_search.
- Read each one's own pricing page yourself with web_fetch by its plain address (https://linear.app/pricing), all in one turn. A page that does not show prices gets one web_search by name and nothing more (your searches are few); a product that no longer sells is left out of the sheet and named in the reply; a price from anywhere but the vendor's own page is marked as such in the sheet's note.
- No parts: a pricing page is public and reads in one call.

## Result
- A follow-up extends the current result with revise. Keep the earlier entries, field definitions and source keys. Fill the same fields for the addition, cite its claims, and update the verdict. Put missing evidence in one line of the reply.
- One **sheet**, one row per product: Product (entity; every row's entity carries the product's logo_host), Model (tag, how the price scales: per seat, usage or flat), Free plan (yes_no), Free limit (text: "10 users", "250 issues"), Entry (money with currency, per seat per month when per seat, billed monthly), Business (money, the next plan up), Annual discount (percent), Enterprise (yes_no: a contact-sales plan). best min on Entry. A value the page does not show stays empty, never "Not shown". note is one sentence of at most 120 characters with the billing basis and the month read ("Per seat per month, billed monthly, September 2026").
- With two or more comparable prices, plot the monthly total for the team size requested, or the entry price when no team size was given. Use bar_horizontal, name the currency and billing basis, and revise the same plot alongside the sheet when a product is added.
- The **reply**: a headline with the recommendation ("$8 per seat, free up to 10 users"), text with the reason drawn from the sheet (where the market clusters, what the free plan must include to compete), figures for the median entry price and the range. Points only for what the sheet cannot say (what a free plan must include here, where the next price step sits), never a row restated.
- Prices exactly as the pages show them; never a remembered price.
