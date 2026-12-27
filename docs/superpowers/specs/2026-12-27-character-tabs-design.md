# Character import, Gear and Skills tabs

**Why.** See your real character (gear, jewels, gems) in Ariadne next to the tree you are planning.

**Constraint.** GGG's OAuth API needs a registered app, and GGG does not accept new registrations
(<https://www.pathofexile.com/developer/docs>, checked 27 December 2026). When it reopens, the API gives PoE2
characters with equipped items, jewels, skills and passives, but no stash, no unequipped items and no computed stats.

## Approaches

1. **Tabs now, filled from Path of Building 2 (PoB2) codes and links; sign-in later.** Chosen. PoB2 already has GGG
   sign-in and its codes carry gear and gems. Each update of the character is a copy and paste.
2. Wait for GGG to accept apps: may never happen.
3. Build the sign-in now, switched off: cannot be tested.

## Design

- A row at the top: `Tree`, `Gear`, `Skills` on the left, `Import character` on the right. Ariadne opens on Tree.
- **Import character** takes a PoB2 code or a link, or a saved file. The character's tree goes to Compare by default;
  replacing the current tree is a choice, so a plan is never overwritten by surprise.
- **Gear:** slots laid out as in the game, then flasks, charms and jewels. Clicking an item shows its details.
- **Skills:** each skill gem with its supports, level and quality.
- The imported character is part of the saved session.
- The parser (`build-codec/src/character.rs`) produces a source-neutral `Character`, so the official API can fill the
  same type later.

**Not included:** editing gear, stash, DPS, item pictures, and a sign-in button that does not work.
