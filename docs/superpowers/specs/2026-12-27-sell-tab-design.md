# Sell tab: prices for items to sell

Approved 2026-12-27.

**Why.** The player has an inventory of items to sell and wants an AI agent to propose a price for each, without typing names.

**Constraint.** GGG's API has no PoE2 stash and no unequipped inventory, and accepts no new apps. Its rules allow reading the
clipboard once per key press with the player aware of it, and forbid undocumented website endpoints.

**Approaches.**
- *Ctrl+C on each item, collected by Ariadne* (chosen): full modifiers, works for inventory and stash; one key press per item.
- *Reading the player's Merchant's Tab on the trade site*: all at once, but the items are publicly for sale meanwhile. Untested.
- *Screenshot of the inventory*: shows icons, no modifiers. Rejected.

**Design.** `build_codec::item_text` parses the copied text. The Sell tab lists items with suggested price, similar prices and
confidence. While "Collect items" is on, a thread watches the clipboard's change counter and reads it once per change; it is off
at every start. Agents use `get_sell_items` (full game text) and `set_item_price`. The agent searches the trade site in the
player's browser; Ariadne makes no price requests.

**Not included.** Listing items, price history, languages other than English, collecting on macOS/Linux (paste works).
