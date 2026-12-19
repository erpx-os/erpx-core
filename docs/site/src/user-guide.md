# User Guide

> **Status: Planned.** End-user guides are written per product journey as each product passes standalone use, Shell integration, and correctness checks. Until a journey is listed as supported on the [Products](products.md) page, treat its description here as a plan, not instructions for live data.

## Start page: Tiles and Inbox

The shared start page is designed around two ideas:

- **Tiles** show key numbers, urgent work, and next steps for your role, visible from the first view.
- **Inbox** collects work that needs your attention, with the company, branch, and last-known time attached.

Each person chooses among the start pages their role allows. The same business screens open standalone, in the Shell, and in separate windows, with platform differences kept behind adapters only. A window keeps its own company and role context, so drafts do not bleed across windows or companies.

> **Planned:** The role-based start page, deep links, and detached-window behavior are part of the shared-base work. This guide will document sign-in, company selection, and start-page choice with screenshots from the real app once verified. Screens use fictional data in all examples.

## Working across windows and forms

Planned guidance, to be confirmed against the shipped screens:

- Long forms opened from the current page use a right-side panel with a fixed header and scrolling body. It takes the full width on narrow screens. Dedicated full-page forms stay inline.
- Detaching work to a separate window either succeeds with the draft intact or fails without losing it. Focus returns to the field you left, or to a clearly indicated point.
- Keyboard search, paste, and Thai IME input complete primary tasks without hover or motion. Reduced-motion mode still shows complete status.
- When a save succeeds but the response is lost, the screen shows an awaiting-result state with the last-checked time. Reopening never charges twice. It does not resend the write command or confirm totals from stale data.

## Reading numbers safely

- Never let decorative imagery obscure numbers, totals, errors, or primary actions. If imagery would crowd the work, it is reduced or removed and the work stays fully readable.
- Check keyboard focus, zoom, contrast, and loading, empty, error, and offline states without relying on color alone.
- Money fields obey per-field permission. If your role cannot read a money field, you cannot see, copy, or export it, even when you can see the same item.

## Product guides

> **Status: Planned for every product.** No product guide is published yet. When a guide is ready, it will state the task goal, the roles involved, the successful outcome, and the legacy entry it replaces, then walk through the steps with fictional data.

Planned guides, one per journey rather than per legacy page: selling and refunds, purchasing and receipts, stock counts, posting and payment, projects and tasks, property stays and room charges, support tickets, field service visits, learning, recruitment, and people administration. See [Products](products.md) for the product list and [Roadmap](roadmap.md) for order.
