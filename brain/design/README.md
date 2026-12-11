# Design

Everything about how Central Hub looks and how UI is built. Start with **[UI-RULES.md](UI-RULES.md)** if you are about to write UI.

| Document | What it is for |
|---|---|
| [UI-RULES.md](UI-RULES.md) | The enforceable rules for anyone (agent or person) writing UI. Read first. |
| [DESIGN.md](DESIGN.md) | The approved design: direction, tokens, type, layout, every screen's behaviour. |
| [COMPONENTS.md](COMPONENTS.md) | Catalogue of base components: image, variants, states, props, accessibility. |
| [IMPLEMENTATION.md](IMPLEMENTATION.md) | How the v2 design is built in `src/`: file layout, migration plan, Tailwind names. |
| [UI-REVIEW-CHECKLIST.md](UI-REVIEW-CHECKLIST.md) | The checklist every UI pull request pastes and ticks. |
| [brand/BRAND.md](brand/BRAND.md) | Brand book: principles, logo, colour, typography, icons, charts, voice, accessibility. |
| [brand/tokens.json](brand/tokens.json) | Source of truth for every token, both themes. |
| [brand/tokens.css](brand/tokens.css) | Generated CSS and Tailwind mapping, ready for `src/styles.css`. |
| [brand/components.css](brand/components.css) | Visual reference CSS for every component state. |
| `brand/logo/`, `brand/icons/`, `brand/providers/` | Logo, the hub icon set, official provider logos. |
| [mockups/](mockups/) | Reference screens for v2 (sample data). |

## v2 "Telemetry" at a glance

![Cover](mockups/00-cover.png)

| | |
|---|---|
| ![Home](mockups/01-home.png) Home | ![Chat](mockups/02-chat.png) Chat with a job running |
| ![Jobs](mockups/03-jobs.png) Jobs | ![Roster](mockups/04-roster.png) Roster |
| ![Extensions](mockups/05-extensions.png) Extensions | ![Usage](mockups/06-usage.png) Usage |
| ![Settings](mockups/07-settings.png) Settings | ![Components](mockups/08-components.png) Components |

Icons and charts: ![Icons and charts](mockups/09-icons-and-charts.png)

Logo, "Orbit" (chosen from six concepts): ![Logo concepts](mockups/10-logo.png)

The mockups use sample project names and data. They were built in Claude as a design canvas and a live design system, which the owner can open from links in the T-021 pull request.
