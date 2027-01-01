# T-223: Small alignment faults in Extensions and the sidebar

- **Type:** bug
- **Status:** open
- **Opened:** 2027-01-01, **Closed:** -
- **GitHub Issue:** -

## Summary
Found with the alignment checker ([T-222](../in-progress/T-222-alignment-checker.md)) on 2027-01-01, and confirmed in a screenshot unless noted.

| Where | Fault | Window |
|---|---|---|
| Extensions, Discover | A long word in a description runs up to 7.7 px under the Add button | 480 px wide (mock) |
| Extensions, Discover | The community text is squeezed to one word per line and runs 3.2 px under "Search the community" | 480 px wide (mock) |
| "Add" window | "Show changes" and "Open source code" start 11 px right of everything above them | 480 px wide (mock) |
| "Add" window | The close button sits 4 px lower than the title (may be meant) | 480 px wide (mock), 1280 px wide |
| Sidebar | "Show more" starts 4 px right of the chat names above it | 1280 px wide |
| New chat | The model button's row starts 2.3 px left of the row above it (not checked by eye) | 1280 px wide |

## Decision
Not decided. The "Add" window's faults come from ghost buttons, whose padding can't be seen, and may be shared by other screens.
