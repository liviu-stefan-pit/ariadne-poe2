# GGG policy and practice on donations for third-party PoE/PoE2 tools

Researched 2026-12-20. Not legal advice. Labels: **[V]** = verified from the cited page during this research; **[I]** = inferred or from memory, not re-verified.

## 1. Official GGG text

### Developer docs: https://www.pathofexile.com/developer/docs
Section "API Policies and Third-Party Requirements". The relevant short quotes:
- [V] "We reserve the right to remove access to any or all of our APIs" (followed by "without notice at our discretion").
- [V] "As a general rule, we cannot allow our Intellectual Property to" ... "be used to generate commercial revenue."
- [V] The examples it gives: "creating and selling physical items, or copying" ... "our assets to make other games."
- [V] Third-Party Notice: "This product isn't affiliated with or endorsed by Grinding Gear Games in any way." Public apps must show this somewhere visible.
- [V] "You may not present your project or tool in a way that could be" construed as developed or officially authorised by GGG.
- [V] Logos: "using our company or game logos in a way that imitates official platforms" is listed as an example of that.
- [V] Other requirements: an identifiable User-Agent header and respect for rate limits ("Exceeding these limits frequently will result in your application access being revoked").
- [V] The docs say nothing about donations, Patreon, Ko-fi, ads or subscriptions. The only money-related rule is the "commercial revenue" sentence.
- [V] Tool types: websites are the lowest risk. Standalone executables are "permitted" but not encouraged. Apps that interact with the game client or its files break the ToU.

### Terms of Use: https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy
- [V] Clause 6: the licence is "for your own personal and non-commercial use".
- [V] Clause 7: some restrictions apply unless GGG gives "prior written approval". 7(8) covers in-game services done "for any form of compensation outside of PoE". 7(2) bans modifying the client "including through third parties and third-party tools". 7(6) bans data gathering and extraction tools.
- [V] Clause 8 (streaming and video): ads are allowed, and creators may "otherwise monetise such Gameplay Content as may be allowed" by the platform. This is the only place the ToU explicitly allows monetization. It covers videos and streams, not tools.
- [V] Clause 24: when linking to the Website you "will not use any Grinding Gear Games logo, trade mark or other proprietary graphic".
- [V] No separate GGG "fan content policy" turned up (unlike Riot, Jagex or Epic).
- [V] The poewiki content licence is CC BY-NC-SA 3.0. The NC term matters if you reuse wiki text.

## 2. GGG staff statements
- [V] No public GGG staff statement (forum, Reddit or Discord) about donations or Patreon for tools turned up in several searches. Novynn's 2016 reply to an "API legal scope" question only pointed to the ToU: "Such things are outlined in our Terms of Use and Privacy Policy" (https://www.pathofexile.com/forum/view-thread/1745420/page/1).
- [V] GGG support's general position, as quoted by users on the forum: GGG does not encourage third-party tools and cannot guarantee a tool is or stays allowed (https://www.pathofexile.com/forum/view-thread/3584808, https://www.pathofexile.com/forum/view-thread/3474232).
- [V] Open case: a "poe2 multitool" app with a reported $5/month premium tier (crafting simulator). A forum thread from 2026-11-29 asks GGG to rule on it. As of 2026-12-09 there was no public GGG reply (https://www.pathofexile.com/forum/view-thread/4020948). Worth watching: it is the clearest paywall case being tested.
- [V] Known enforcement targets traffic and abuse, such as excessive requests and POESESSID misuse, not business models. No case was found of GGG acting against a tool over donations or ads.

## 3. Precedents

| Tool | Monetization | Source | GGG action? |
|---|---|---|---|
| Awakened PoE Trade | Patreon (README badge, FUNDING.yml `patreon: awakened_poe_trade`) | [V] github.com/SnosMe/awakened-poe-trade | None known |
| Exiled Exchange 2 (APT fork for PoE2) | FUNDING.yml still points to awakened_poe_trade Patreon | [V] github.com/Kvan7/Exiled-Exchange-2 | None known |
| Sidekick | Buy Me a Coffee (README + FUNDING.yml) plus the GGG disclaimer | [V] github.com/Sidekick-Poe/Sidekick | None known |
| NeverSink filter / FilterBlade | Patreon + PayPal. **Patreon-exclusive Filter Auto-Updater** (a perk for supporters; the filter itself stays free) | [V] github.com/NeverSinkDev/NeverSink-Filter-for-PoE2 | None known |
| poe.ninja | Patreon via /support page | [V] (search snippet: support "via the Patreon button") https://poe.ninja/support | None known |
| Craft of Exile | "Become a patreon", "Log in with patreon", Donate link, and a GGG disclaimer | [V] https://www.craftofexile.com/ | None known |
| poe2db.tw | Patreon link in nav. Ads [I] | [V] https://poe2db.tw/ | None known |
| PoE Lab | Donate page | [V] https://www.poelab.com/donate/ | None known |
| Xiletrade | Optional donations, "not intended to be used for profit" | [V] https://maxensas.github.io/xiletrade/ | None known |
| Path of Building Community | No donation, Patreon or Ko-fi links on the site or README | [V] https://pathofbuilding.community/ | n/a |
| PoE Overlay (community fork) | No donation links in README. Has a GGG disclaimer. The Overwolf version, PoE Overlay II, runs Overwolf ads [I] | [V] README | None over money. Earlier GGG comments were about request spam [I] |
| Maxroll | Ads plus a paid ad-free option | [V] https://maxroll.gg/d3/news/maxroll-launches-ad-free-options | None known |
| Mobalytics | Ads plus Mobalytics Plus subscription (cross-game, ad-free) | [V] https://app.mobalytics.gg/tft/plus | None known |
| poe.trade (xyz, historical) | Ad-supported [I]. Shut down after the trade API moved to whitelisting/official trade, not over monetization [I] | https://pathofexile.com/forum/view-thread/2036957 | No monetization action known |

In short, donations, Patreon, and ad-supported sites are the norm across the major PoE tool ecosystem. Several operate openly, some with GGG-adjacent visibility. No evidence was found of GGG objecting to any of them over monetization.

## 4. Donations vs paywalls vs ads
- [V] GGG's written texts draw no explicit line between donations, paywalls and ads. The only rule is the broad "commercial revenue" sentence, and its examples are merchandise and asset reuse.
- [I] In practice GGG tolerates optional donations, Patreon, and ads on informational sites. Paywalled features built on GGG data or the API are the gray zone the community challenges (see the multitool thread), and they fit the "commercial revenue" wording most directly. Mobalytics and Maxroll paywall only ad removal, not game-data features. FilterBlade gates only a convenience updater.
- [I] Since GGG can revoke API access at its discretion, any donation-funded tool carries that residual risk, whatever the community norm.

## 5. Conclusion
**An optional, non-paywalled donation button is in line with established practice [V precedents] and does not contradict any written GGG text [V]. However, GGG has never explicitly blessed donations [V: no statement found], so it stays tolerated rather than approved [I].**

Conditions to follow (from the docs [V], plus best practice [I]):
1. Every feature stays free. No supporter-only features or early access, and no paywalled game data. Keep any "thanks" perks cosmetic, or skip them [I].
2. Show the exact third-party notice prominently: "This product isn't affiliated with or endorsed by Grinding Gear Games in any way." [V]
3. Don't use GGG or PoE logos in a way that suggests the tool is official, and don't put GGG logos or trademarks in the donation UI or the app branding. [V docs + ToU cl. 24]
4. Word the button as voluntary support for development or hosting costs, not as a purchase of game content [I].
5. Don't sell anything using GGG assets: no merch, no paid exports of extracted art or data [V example list].
6. Follow the API rules: identifiable User-Agent, rate limits, OAuth registration if you use the API. Don't interact with the game client or its files [V].
7. Keep ads, if any, separate from donations and avoid RMT ads (Maxroll explicitly polices those) [I].
8. If you want certainty, email GGG (oauth@grindinggear.com / support) for written confirmation. ToU clause 7 contemplates "prior written approval" [V wording, I applicability].
