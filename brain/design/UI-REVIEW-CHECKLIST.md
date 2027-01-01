# UI review checklist

Paste this into every PR that changes UI, tick each line, and attach screenshots of each changed screen (dark theme; light too if colours changed). Reviewers (people or the `code-reviewer` agent) reject a PR with an unticked line that applies.

```md
### UI checklist
- [ ] Matches the mockup / DESIGN.md for this screen (link: …)
- [ ] Every screenshot opened and looked at: nothing misaligned, clipped, overlapping or unevenly spaced, neighbours included
- [ ] `node scripts/cdp/cdp.mjs align` run on each changed screen and state; every "off" fixed or explained, result in the ticket
- [ ] Only `src/ui/` components; no hand-rolled buttons, inputs, menus or dialogs
- [ ] Only tokens: no raw hex, rgb(), Tailwind palette colours or arbitrary values
- [ ] Blue only for running/live/focus; state colours come with an icon, dot or word
- [ ] Providers shown with the official logo in a ProviderMark; no recoloured or home-made logos
- [ ] Icons from the hub set at the right size; no other icon library or emoji
- [ ] Mono for machine text (tokens, costs, paths, ids); serif only in orchestrator replies
- [ ] One primary button per region; destructive actions go through a Dialog that names the thing
- [ ] Copy: sentence case, verb + object buttons, units on costs and tokens, errors say what to do; no middle dots
- [ ] Keyboard: reachable, visible focus ring, Esc closes overlays; icon-only buttons have aria-label
- [ ] Contrast unchanged (tokens not lightened); works in dark and light
- [ ] Empty, loading, error and long-text states handled (truncate with a tooltip)
- [ ] No secrets rendered; config writes only after a preview
- [ ] `npm run typecheck` and `npm run build` pass
- [ ] Screenshots attached
```
