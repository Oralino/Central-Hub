# Changelog

## [0.1.21](https://github.com/Oralino/Central-Hub/compare/v0.1.20...v0.1.21) (2027-01-02)


### Features

* add Grok through its CLI and its API (T-230) ([4aabc76](https://github.com/Oralino/Central-Hub/commit/4aabc76826f242fe7bafa9b02bde779a07361c1b))
* add the Grok CLI and the Grok API as providers (T-230) ([81beb98](https://github.com/Oralino/Central-Hub/commit/81beb98b6ff013f5c422311d45cbc2b530089d48))
* list the local models in memory and who uses them (T-232) ([99bb817](https://github.com/Oralino/Central-Hub/commit/99bb817ec0b471bcdebd6be834efff86298ee13f))
* show Grok in menus, settings, roster and usage (T-230) ([6490cdb](https://github.com/Oralino/Central-Hub/commit/6490cdb3024db120aa027db8f983389fc3fc0267))
* show Grok's extensions and add MCP servers to it (T-230) ([1e1a354](https://github.com/Oralino/Central-Hub/commit/1e1a354f2245e780a46f0fe5695baaf33c19e3f3))
* show the local models' load state in the rail (T-232) ([abce2c0](https://github.com/Oralino/Central-Hub/commit/abce2c06b9e3fd5ca07799acf615a9c606b18890))
* show which local model is loaded (T-232) ([09347a7](https://github.com/Oralino/Central-Hub/commit/09347a7432908721574e595185cc76c77eb62a2d))


### Bug Fixes

* count a build job's lead as using its local model (T-232) ([fa522c9](https://github.com/Oralino/Central-Hub/commit/fa522c9002586f8d0eca81f5c8a7e663ab403614))
* count Grok's cached tokens once and show its own error text (T-230) ([efa604f](https://github.com/Oralino/Central-Hub/commit/efa604f75f52e7520e40b7096365b0fcdd5d28af))
* count the Grok API's context right and date far resets (T-230) ([928a73e](https://github.com/Oralino/Central-Hub/commit/928a73eedc402c2de6efaef268a3ec8d2f22e6fc))
* forget a failed local model load once it works (T-232) ([cc7cc5e](https://github.com/Oralino/Central-Hub/commit/cc7cc5e5029d28fb27454aebfe091f88da7657d3))
* keep Auto mode off local models after a model switch (T-231) ([589947e](https://github.com/Oralino/Central-Hub/commit/589947eeb7732adfb7cae38624af1bc69d4c1701))
* one copy of the model code, and Auto mode off local models (T-231) ([9c6a1e9](https://github.com/Oralino/Central-Hub/commit/9c6a1e943493739d74e28fb2588bed988b0c4069))
* say when a local model was started in Strata (T-232) ([a3b1baa](https://github.com/Oralino/Central-Hub/commit/a3b1baa11fc86623f03aa55bc0bb1ba51419b6a6))

## [0.1.20](https://github.com/Oralino/Central-Hub/compare/v0.1.19...v0.1.20) (2027-01-01)


### Features

* add overlap, squeeze, truncation and oval checks to align.mjs (T-225) ([b669a46](https://github.com/Oralino/Central-Hub/commit/b669a468eaa4ce9a937ace90995bdb778ef31458))
* color code, diffs and file names in chat replies (T-220) ([608be1e](https://github.com/Oralino/Central-Hub/commit/608be1e40fa79dd73de04655e2a492c952175a8a))
* color code, diffs and file names in chat replies (T-220) ([64b5ca6](https://github.com/Oralino/Central-Hub/commit/64b5ca6085f282bd02ed2deb0dcd92299afc2908))
* use GitHub's colors for links and code (T-220) ([ee30844](https://github.com/Oralino/Central-Hub/commit/ee30844cd84f02056e7802d403fe0e1fcfa10273))


### Bug Fixes

* align phone screens, desktop timeline, and spinner bounds (T-224) ([a750677](https://github.com/Oralino/Central-Hub/commit/a75067754fbc5f40324569af548f6b98b6c3e419))
* documents follow the chat font and line spacing (T-218) ([5199fb9](https://github.com/Oralino/Central-Hub/commit/5199fb91104d25b90f839f604f05ff65017dfc3d))
* give every chat its own branch (T-228) ([a06de82](https://github.com/Oralino/Central-Hub/commit/a06de824a798f06664ffd874922e7bb6bc4ea476))
* give every chat its own branch (T-228) ([3a7129b](https://github.com/Oralino/Central-Hub/commit/3a7129bb3c20bc943c15161b89f1a2f1c0e32840))
* keep a linked image from nesting a link in a link (T-219) ([2313f9a](https://github.com/Oralino/Central-Hub/commit/2313f9a9072aeac2b7d934109e6e2ddb94b34c9c))
* keep old extension cards out of other chats (T-221) ([0167074](https://github.com/Oralino/Central-Hub/commit/0167074cd6d120fd06535e8c5b2952757b2209c3))
* keep the chat's width when the text size changes (T-218, T-219) ([be864a8](https://github.com/Oralino/Central-Hub/commit/be864a8c5150f6ec4bcb8b1f0faa42a8ae3deea6))
* keep the chat's width when the text size changes (T-218) ([0c3cdac](https://github.com/Oralino/Central-Hub/commit/0c3cdac4c4e5ef836ac5ac0d757730a0eedde57a))
* line up buttons without a border with the content around them (T-223) ([d869334](https://github.com/Oralino/Central-Hub/commit/d869334b7c67b58be103a10c0518a675abce040a))
* line up every screen (T-224) ([c9af181](https://github.com/Oralino/Central-Hub/commit/c9af181613f52682bfa5ea48072e2ecabc6b5a25))
* line up the file viewers and the phone's chat Overview (T-224) ([da84308](https://github.com/Oralino/Central-Hub/commit/da84308bdf07b7a75c81022dcffa4d28f814ef64))
* old extension cards, alignment checker, and UI alignment (T-221 to T-225) ([dc7b215](https://github.com/Oralino/Central-Hub/commit/dc7b2155bc9f15ab1136c0bf739fc58efa6ec044))
* open a chat's file cards on the phone (T-226) ([afc0044](https://github.com/Oralino/Central-Hub/commit/afc00442049407f4ddf23b4a041810c77cd73a5b))
* open a chat's file cards on the phone (T-226) ([8672319](https://github.com/Oralino/Central-Hub/commit/8672319f3b1ec277f5d92c09268894cb3ef5b755))
* open HTML mockups directly and visibly in built-in browser (T-227) ([805ceea](https://github.com/Oralino/Central-Hub/commit/805ceea71e10872a64f0275df45ebfec7c855486))
* open HTML mockups directly and visibly in built-in browser (T-227) ([72f2b3a](https://github.com/Oralino/Central-Hub/commit/72f2b3a0e723d7689b487b7f7b3790e1f66231ef))

## [0.1.19](https://github.com/Oralino/Central-Hub/compare/v0.1.18...v0.1.19) (2026-12-31)


### Bug Fixes

* keep a chat's model, level and steered messages (T-215, T-216) ([dc8a885](https://github.com/Oralino/Central-Hub/commit/dc8a885f63b0e5aa15ea827d1401d7904062f9c0))
* keep a chat's model, level, steered messages and reply times (T-215, T-216, T-217) ([69062f1](https://github.com/Oralino/Central-Hub/commit/69062f1370c72061a70ba746894cd6a7f7e2e4f8))
* keep the level in Codex chats and each reply's own time (T-215, T-217) ([1fa0dc3](https://github.com/Oralino/Central-Hub/commit/1fa0dc3693888b141d7b6a4997c51356d0ffba4a))
* save how long each reply took, so it survives a restart (T-217) ([b9bef3a](https://github.com/Oralino/Central-Hub/commit/b9bef3a05a67debab5912f66576e836e5e317a85))

## [0.1.18](https://github.com/Oralino/Central-Hub/compare/v0.1.17...v0.1.18) (2026-12-29)


### Features

* discover extensions, community search and updates (T-212) ([b7db142](https://github.com/Oralino/Central-Hub/commit/b7db1421a756af724b1451a70b22ec63c47ae94e))
* discover extensions, community search and updates (T-212) ([089749e](https://github.com/Oralino/Central-Hub/commit/089749e7ff11a742058edd8803fd8e0643b32af1))
* find and add extensions from any chat (T-211) ([223bd7b](https://github.com/Oralino/Central-Hub/commit/223bd7bc2becf30c6c15608309193173ff3f2d13))
* find and add extensions from any chat (T-211) ([90e8eb2](https://github.com/Oralino/Central-Hub/commit/90e8eb262d6e3e2348f225291496088fecc40c34))


### Bug Fixes

* ask for a plugin's sign-in before the chat goes on (T-214) ([c763b73](https://github.com/Oralino/Central-Hub/commit/c763b736794fe1c7e1d198522cf69d80f94687f1))
* keep typed commands exact on a phone, and tidy the extension screens there (T-214) ([6c0a94b](https://github.com/Oralino/Central-Hub/commit/6c0a94bead69c3e9f756d4abe77150a7402349b9))
* skip a sign-in Claude Code still has, and say when Codex can't load a plugin's server (T-214) ([0113a12](https://github.com/Oralino/Central-Hub/commit/0113a124c1d837f408112ce80ee04474168fe35a))
* start a new server once so its first download is done (T-212) ([3e5facd](https://github.com/Oralino/Central-Hub/commit/3e5facd5a4bdef651dbc2f667c6b5d16963672b0))

## [0.1.17](https://github.com/Oralino/Central-Hub/compare/v0.1.16...v0.1.17) (2026-12-29)


### Features

* add Auto permission mode, the default for every chat (T-209) ([d20dba7](https://github.com/Oralino/Central-Hub/commit/d20dba7c77fea5f04e2155a876e93829438694bd))
* add Auto permission mode, the default for every chat (T-209) ([e26c0b0](https://github.com/Oralino/Central-Hub/commit/e26c0b0a2ebe8c210e73c4db6f7d246dafa1241d))
* add embedded Gemini web view in sidebar (T-210) ([b2089a6](https://github.com/Oralino/Central-Hub/commit/b2089a6607d8cbb0efdfef5b966f408a1ab762cb))
* add Gemini's menu and notebooks to the Gemini view (T-210) ([682f19b](https://github.com/Oralino/Central-Hub/commit/682f19b2033d22aa9b878b821a7aecd574917802))
* add the contract and mockup of the native Gemini chat (T-210) ([30bd2ca](https://github.com/Oralino/Central-Hub/commit/30bd2caa7948144263f67fff04fc78a3b7b5b9f5))
* chat with Gemini in Central's own screen (T-210) ([b037e39](https://github.com/Oralino/Central-Hub/commit/b037e3942a90d97b97be89099f676ad3a1ab2826))
* chat with Gemini inside Central (T-210) ([4ba8474](https://github.com/Oralino/Central-Hub/commit/4ba84741c8294cdbae387334e32deed63ca72531))
* keep agent messages in place in every chat, and fix the phone's chat (T-207, T-208) ([6fc0121](https://github.com/Oralino/Central-Hub/commit/6fc012178c7fa4be83be98bc413ba6efb28d3a98))
* keep the agent's messages in place while a reply runs (T-207) ([4b28914](https://github.com/Oralino/Central-Hub/commit/4b28914be73e336082431a9b0392dfb0f2e8d8c8))
* name the steps of Codex and Antigravity like Claude's (T-207) ([391be8a](https://github.com/Oralino/Central-Hub/commit/391be8ad88829ea80b21b772abef7789681da5b8))
* open a step to the agent's thought, not its command (T-207) ([b41cfc5](https://github.com/Oralino/Central-Hub/commit/b41cfc503196c14e2c9c3b632ba8f2fe1030ff65))
* show failed commands, step details and thoughts for Codex and Antigravity (T-207) ([e5dc813](https://github.com/Oralino/Central-Hub/commit/e5dc8135829fcc5fa942c8fc2aca6dba66798bb3))
* show the agent's steps as a quiet count, in its own words when opened (T-207) ([125b042](https://github.com/Oralino/Central-Hub/commit/125b042dbdd67e06557cb3077038b433925a6599))


### Bug Fixes

* allow Google post-login redirect hosts in Gemini web view (T-210) ([8b9e9ce](https://github.com/Oralino/Central-Hub/commit/8b9e9ce2bfc3585a70c36ce40807e5dd308482e5))
* ask before cd home, named drives and wildcards that climb out (T-209) ([134da7c](https://github.com/Oralino/Central-Hub/commit/134da7cb36a48c547e204b375ed7208ee9c7eeff))
* commit worker files, keep permission blocks, surface ready-to-finish and unreadable PRs (T-138, T-162, T-163, T-166) ([b8fbd0a](https://github.com/Oralino/Central-Hub/commit/b8fbd0acb1dca762532dddfa72fae39092c74704))
* follow the chat's end right after a jump or a chat switch (T-208) ([9604d0c](https://github.com/Oralino/Central-Hub/commit/9604d0c685cfd3e4e2092e528e276782cc23adac))
* keep chat titles while a Gemini section is open (T-210) ([fdc5a6d](https://github.com/Oralino/Central-Hub/commit/fdc5a6d2b5d92549c6fabb6fc5f33610c81204da))
* keep the chat header readable when narrow, and review fixes (T-207) ([6bc41e4](https://github.com/Oralino/Central-Hub/commit/6bc41e44075ae4a40e946595b0dd9fafc8381a02))
* keep the phone's chat at its end, its tasks closed and nothing wider than the screen (T-208) ([65f9831](https://github.com/Oralino/Central-Hub/commit/65f9831931f8ad9da743092600fb136b634544fb))
* let the first opened step take its own clicks (T-207) ([3bedcb0](https://github.com/Oralino/Central-Hub/commit/3bedcb0c4f54189b00719d350c4abf5704c80953))
* never show one Gemini chat under another's title (T-210) ([301e3c4](https://github.com/Oralino/Central-Hub/commit/301e3c4913a5a0e528b5f1cc24b598c9e827ac12))
* recover settings.json value by value and guard lost limits (T-203) ([1f33995](https://github.com/Oralino/Central-Hub/commit/1f339958580681d3e2d0fc7012cc73e26cd74419))
* resolve eight open bugs and remove remaining middle dots (T-137) ([4b6730d](https://github.com/Oralino/Central-Hub/commit/4b6730d5326dfaffe3d570f0b6a7d30617309511))
* send [@file](https://github.com/file) rule imports to Codex and Antigravity (T-137) ([b911968](https://github.com/Oralino/Central-Hub/commit/b9119689ffec62bc4cb9047bef88771092280344))
* send only to the Gemini chat on screen (T-210) ([79e935e](https://github.com/Oralino/Central-Hub/commit/79e935e207f057d3c8a5c4aa1201fbadd0c9f9e7))
* show a thought in progress under its step (T-207) ([e082e65](https://github.com/Oralino/Central-Hub/commit/e082e6523a6748892332726e2841220ea41b8299))
* strip /plan prefix before hub-handoff wrapper (T-191) ([ce71a69](https://github.com/Oralino/Central-Hub/commit/ce71a698d7a9cc15345204fcd1cd394e5254ddc8))

## [0.1.16](https://github.com/Oralino/Central-Hub/compare/v0.1.15...v0.1.16) (2026-12-28)


### Features

* connect FreeLLMAPI or OmniRoute as Central API (T-205) ([d068441](https://github.com/Oralino/Central-Hub/commit/d068441bac9b2c45448b39c1cc478ccf4b96248f))
* connect your own FreeLLMAPI as Central API, and remove our router (T-205) ([1713341](https://github.com/Oralino/Central-Hub/commit/1713341b4b0fec0569e2a9c6dc8b834f81ae00c2))
* move the roster to Central API and document it (T-205) ([90dfd3a](https://github.com/Oralino/Central-Hub/commit/90dfd3a8856e83c50a15919bc542c907c274084f))
* start Claude Code chats on Central API slim (T-205) ([80d6380](https://github.com/Oralino/Central-Hub/commit/80d6380190773cbe73ed44ac6b41cc77b3ecbfe5))


### Bug Fixes

* keep roster members this version can't read and take back rosters set aside (T-202) ([62c535a](https://github.com/Oralino/Central-Hub/commit/62c535a82ac4d71ff8a69df1a7ac74ba0b9a7598))
* keep the router's key with its address, and offer FreeLLMAPI only (T-205) ([778a480](https://github.com/Oralino/Central-Hub/commit/778a480941166e578c2b25a7960555dad0bd9d25))
* keep the team choice and the stop rule in slim chats (T-205) ([929f244](https://github.com/Oralino/Central-Hub/commit/929f244ef282ce1f117b00369126e8c562142684))
* leave the rule files out of plain chats (T-194) ([5d6beee](https://github.com/Oralino/Central-Hub/commit/5d6beee835a4a142e7a511fb558c0320cf87280b))


### Reverts

* remove Central's own API router (T-193 to T-200) (T-205) ([c762b26](https://github.com/Oralino/Central-Hub/commit/c762b26bb3b998bd55efa99a969c9565591d0df3))

## [0.1.15](https://github.com/Oralino/Central-Hub/compare/v0.1.14...v0.1.15) (2026-12-27)


### Features

* add a Phone button with a QR code that pairs and installs Central (T-192) ([92c813d](https://github.com/Oralino/Central-Hub/commit/92c813db2ccff4e01dc44bc93d8d78802084e686))
* confirm hidden risky options from phones and draw the Phones settings (T-188) ([9c2f2c8](https://github.com/Oralino/Central-Hub/commit/9c2f2c86f08a7a9994747daa66a510ecfa7b3fc5))
* group phone chats by project folder and model subfolder (T-189) ([57b7aba](https://github.com/Oralino/Central-Hub/commit/57b7ababcf278b33322c1d6d28be3e02895d7f99))
* guide Tailscale setup from the Phone popup and link to its settings (T-192) ([4371846](https://github.com/Oralino/Central-Hub/commit/4371846a8d4d6313ef8ff59624341b498c7ed36c))
* live-sync active chat runs between desktop and phone (T-187) ([447d2ed](https://github.com/Oralino/Central-Hub/commit/447d2ed9b2a89995a341b2635d261924e15fbbbc))
* mobile companion app with Tailscale pairing, tools and live chat sync (T-187) ([89eb0a6](https://github.com/Oralino/Central-Hub/commit/89eb0a6f7111bf9a3f489534fde55ce62044ae77))
* open files with a tap and name every confirmation on the phone (T-189) ([433b385](https://github.com/Oralino/Central-Hub/commit/433b385eddaafda853299b419661e73795735c05))
* phone app mockup and phone test (T-187) ([9fddf98](https://github.com/Oralino/Central-Hub/commit/9fddf984dbe9486018be4d8ed0f00cea8f3426aa))
* phone app shell, pairing and Needs you (T-188) ([f7c4dfe](https://github.com/Oralino/Central-Hub/commit/f7c4dfeb594abd96c75cd1a4823bc01b727eebb2))
* Phone button with a QR code that pairs and installs Central (T-192) ([f8ac9b2](https://github.com/Oralino/Central-Hub/commit/f8ac9b25b17f186174d3ad76719c97f6d8542c1f))
* phone notifications, a chat's tools and the Phones settings page (T-189, T-190) ([f0e5bc6](https://github.com/Oralino/Central-Hub/commit/f0e5bc6ef64da9d5b062402a0911b5ddf9fda535))
* phone server with pairing, a command gate and fingerprint checks (T-188) ([159c640](https://github.com/Oralino/Central-Hub/commit/159c640872c5415ce0dd63c1c19b87411fd78e50))
* show the desktop's chats, jobs, usage, roster and extensions on the phone (T-189) ([e6a4860](https://github.com/Oralino/Central-Hub/commit/e6a4860ba4bc466fc0e534c077d50baa79a9fc14))
* touch sizes and a phone layout for the shared screens (T-189) ([ac2adad](https://github.com/Oralino/Central-Hub/commit/ac2adad5cd76b7a6854135a84f9b6ed5741b09b2))


### Bug Fixes

* close ways around the phone's folder check and confirmations (T-188) ([da2adf2](https://github.com/Oralino/Central-Hub/commit/da2adf27d6bc8f4f978bce7e6d0a052171a323a0))
* harden phone confirmations, hidden browser capture and review findings (T-187, T-189) ([40fd35f](https://github.com/Oralino/Central-Hub/commit/40fd35f4e6d9a399b5f473ec7a58164e2b390fb1))
* queue an unread steer only on its own device and list new chats at once (T-187) ([b70b39c](https://github.com/Oralino/Central-Hub/commit/b70b39cbd54027e5ffc219eee2789e7e3389a654))
* show This computer and the PC's theme on the phone (T-189) ([43d126a](https://github.com/Oralino/Central-Hub/commit/43d126a7a9683915ea1df2109b1dde60676d6b4e))

## [0.1.14](https://github.com/Oralino/Central-Hub/compare/v0.1.13...v0.1.14) (2026-12-27)


### Features

* rename chats, and new chats name themselves (T-175) ([7e81793](https://github.com/Oralino/Central-Hub/commit/7e817932f412e795cb004eee4b1a82927adbaf58))
* rename chats, and new chats name themselves (T-186) ([06aac70](https://github.com/Oralino/Central-Hub/commit/06aac705b8d12548955818deb8a78484586914e3))


### Bug Fixes

* keep the title line hidden and a chat's own title through a model switch (T-186) ([ed37f75](https://github.com/Oralino/Central-Hub/commit/ed37f7523dfb4d1ef19ef0ddb9c735c20122eb50))
* name a new chat in a call of its own when its model skips the title (T-186) ([4a4f24e](https://github.com/Oralino/Central-Hub/commit/4a4f24e1c81c4d562590da08775e112e8ac74e32))

## [0.1.13](https://github.com/Oralino/Central-Hub/compare/v0.1.12...v0.1.13) (2026-12-27)


### Features

* give Claude's own pages their own sidebar card (T-178) ([51afa23](https://github.com/Oralino/Central-Hub/commit/51afa231ed88531f770bf48ee362eb7208000328))
* open the project's HTML files in the built-in browser (T-170, T-171, T-172, T-173) ([a01a09e](https://github.com/Oralino/Central-Hub/commit/a01a09ef1237c952c3a751f6d64c3095d910f985))
* open the project's HTML files in the built-in browser (T-170) ([43c1d99](https://github.com/Oralino/Central-Hub/commit/43c1d998f432ccd8e3df3bc3a4c06c5571fb84f8))


### Bug Fixes

* a late job status report no longer brings back an old prompt (T-171) ([d53ff66](https://github.com/Oralino/Central-Hub/commit/d53ff668ca59dc2ad14a58633b83c5a9ddde02c0))
* add a Load older messages button to long chats (T-185) ([94fe60e](https://github.com/Oralino/Central-Hub/commit/94fe60e0848ff1720045d61258525c9cd1286434))
* add a Load older messages button to long chats (T-185) ([7ac0d41](https://github.com/Oralino/Central-Hub/commit/7ac0d4153a72e3e4c44029593527914b0adcb586))
* answer every UI call even when its command crashes (T-183) ([58f53ac](https://github.com/Oralino/Central-Hub/commit/58f53ac99be675ea1b0dbe1b533298b35d367a7a))
* bars in a job's Activity timeline no longer cover each other (T-175) ([ecd18fc](https://github.com/Oralino/Central-Hub/commit/ecd18fc1727e308fb1446a564b26ef099d7a4453))
* bars in a job's Activity timeline no longer cover each other (T-175) ([03c3c34](https://github.com/Oralino/Central-Hub/commit/03c3c341d21941b8f3bba2487d0553d00b7e19dd))
* Central finds its own window while a browser page is open (T-173) ([1f59e5c](https://github.com/Oralino/Central-Hub/commit/1f59e5c2962f3cd7acad7c6fe5629c0ab9e70703))
* keep a build job's unmerged work when it ends (T-176) ([47898af](https://github.com/Oralino/Central-Hub/commit/47898af2da443b958d1627bd34a940a662bd04a7))
* keep one waiting message per chat and never lose a queued one (T-180) ([4c740f1](https://github.com/Oralino/Central-Hub/commit/4c740f1c8c33df43d80d25c23fd6a26c09554133))
* keep spaces between streamed pieces in job logs (T-181) ([007092b](https://github.com/Oralino/Central-Hub/commit/007092b55ae1519649677e906ac45f9972573201))
* let crash guards work in release builds (T-179) ([acbe5c9](https://github.com/Oralino/Central-Hub/commit/acbe5c90ebac7b2b3079cc0ec408e2194a7d0294))
* release what a crashed background thread was holding (T-183) ([7c5c71a](https://github.com/Oralino/Central-Hub/commit/7c5c71a5af4535cb7ff37931803c23fcfc5e14d5))
* report failed links in replies and pull requests too (T-184) ([2750f0a](https://github.com/Oralino/Central-Hub/commit/2750f0ab99d46efe646207b5d1fd921f545127ad))
* say so when an external link can't be opened (T-184) ([00c88d2](https://github.com/Oralino/Central-Hub/commit/00c88d2d7a1d1a939ed48378e564d338a7c569f6))
* show long command output lines instead of dropping them (T-182) ([b95454b](https://github.com/Oralino/Central-Hub/commit/b95454b0ed0f1ad7a51c5221e76b5390ed5e9d4a))
* show the HTML preview on white paper in the dark theme (T-172) ([4eb68e2](https://github.com/Oralino/Central-Hub/commit/4eb68e23088bc79021318d80d076cf736c11f244))

## [0.1.12](https://github.com/Oralino/Central-Hub/compare/v0.1.11...v0.1.12) (2026-12-25)


### Bug Fixes

* keep build job tasks and subagents out of the sidebar's projects (T-168) ([f4fa6a5](https://github.com/Oralino/Central-Hub/commit/f4fa6a55deef04adfec260a9186ee98e6195eecd))
* keep job tasks, subagents and scratch chats out of Projects (T-168, T-169) ([ca63e8c](https://github.com/Oralino/Central-Hub/commit/ca63e8c61b791474757c616c19ea9d92111bd276))
* keep reply steps closed once the owner collapses them (T-167) ([844fdb0](https://github.com/Oralino/Central-Hub/commit/844fdb0b7b6f2bb03722f068d6c21a8b8eefd0ae))
* keep scratch chats out of Projects and archived Antigravity chats in Archived (T-168, T-169) ([c7acb36](https://github.com/Oralino/Central-Hub/commit/c7acb365c53d06685ba619ab5b04ec1a74493df1))

## [0.1.11](https://github.com/Oralino/Central-Hub/compare/v0.1.10...v0.1.11) (2026-12-25)


### Features

* a calmer Home that says first what matters now (T-165) ([b09020a](https://github.com/Oralino/Central-Hub/commit/b09020a983aeaffa99184d307ec09c6440c11a06))
* a calmer Home that says first what matters now (T-165) ([c16175d](https://github.com/Oralino/Central-Hub/commit/c16175dd4eba7ddff7f6b0da51145b7c71a463c4))
* a failing pull request on Home names its project (T-165) ([02e30f8](https://github.com/Oralino/Central-Hub/commit/02e30f8988db5f7aba37a67790dab3bbb077a024))

## [0.1.10](https://github.com/Oralino/Central-Hub/compare/v0.1.9...v0.1.10) (2026-12-25)


### Features

* a calmer Extensions tab with rows that open in place (T-159) ([dd2077d](https://github.com/Oralino/Central-Hub/commit/dd2077d31d484528bfc9831b57616e07fb86f4e6))
* a calmer Jobs tab and Review view (T-161) ([561f782](https://github.com/Oralino/Central-Hub/commit/561f78210bf743ad9cdff522fb3dd229d5caeb15))
* a calmer Jobs tab and Review view (T-161) ([c390a55](https://github.com/Oralino/Central-Hub/commit/c390a554f2677916689d05d1a4541482c9e54157))
* a calmer Roster with rows that open in place (T-160) ([a260f06](https://github.com/Oralino/Central-Hub/commit/a260f06f97aee75a30fee9a96b50af27e91719e9))
* a calmer Usage tab built around plan limits (T-157) ([0adc168](https://github.com/Oralino/Central-Hub/commit/0adc168240507f4579b498ad3c39389394137991))
* rebuild the Extensions tab as one calm list (T-159) ([c7bf759](https://github.com/Oralino/Central-Hub/commit/c7bf759f8ac7c4e5f9ae1b9a2e91e98c9573722d))
* redesign the Usage tab around plan limits and one chart (T-157) ([d07f45d](https://github.com/Oralino/Central-Hub/commit/d07f45dd016f052a451ba4a89d47853ffaa8423f))
* Roster rows that open in place, with load settings inside (T-160) ([cc12314](https://github.com/Oralino/Central-Hub/commit/cc12314150dd09b4a0812a1c41f0a65e8d8c90cd))
* split the usage series by provider, model and chat (T-157) ([77ac75c](https://github.com/Oralino/Central-Hub/commit/77ac75c797cc0e7dacd54630f6952737d74639f5))
* widen the Usage page and grow its chart on big windows (T-157) ([2d7106d](https://github.com/Oralino/Central-Hub/commit/2d7106d5115dbf3c0e65a4cc7018608cea133c1d))


### Bug Fixes

* a refused request to a local server gets its answer instead of a connection reset (T-164) ([1eb45fd](https://github.com/Oralino/Central-Hub/commit/1eb45fd7903a2762a0e360b8bdd6090ceeccd3f8))
* messages to an agent name the branch of the waiting work, and GitHub logs are readable (T-161) ([edf8465](https://github.com/Oralino/Central-Hub/commit/edf8465b15acc79b333f0a9575f7d8ca66759fbb))

## [0.1.9](https://github.com/Oralino/Central-Hub/compare/v0.1.8...v0.1.9) (2026-12-23)


### Bug Fixes

* show one row per member in the Team box (T-156) ([540fa9e](https://github.com/Oralino/Central-Hub/commit/540fa9e3894de061f696172a3b8746ad9e718f34))
* show one row per member in the Team box instead of one per run (T-156) ([2fe6cb5](https://github.com/Oralino/Central-Hub/commit/2fe6cb5600720e7526f2f4b24c1b5149faa1a0a3))

## [0.1.8](https://github.com/Oralino/Central-Hub/compare/v0.1.7...v0.1.8) (2026-12-23)


### Features

* ask the owner on a card in Antigravity chats, keep Central's commands to its own window (T-140, T-154) ([64c59d3](https://github.com/Oralino/Central-Hub/commit/64c59d38e3ab332ddc42e41c456311bec1280204))
* group the panel's Overview into boxes (T-151) ([7d16587](https://github.com/Oralino/Central-Hub/commit/7d1658718ddacbd1ed296d7581c214a2a4c13f9b))
* one side panel with a rail of tools (T-151) ([147e095](https://github.com/Oralino/Central-Hub/commit/147e095242e061e051a92f2c1081c3df539d2467))
* one side panel, approval cards for Antigravity, and fixes (T-151, T-152, T-153, T-140, T-154, T-155) ([cc2461f](https://github.com/Oralino/Central-Hub/commit/cc2461f7149af4c42e8c591e72a8d7158774a971))
* several terminals, unsaved-edit warning and a narrow Changes view (T-151) ([19676dd](https://github.com/Oralino/Central-Hub/commit/19676dd8b437e7ce600c6afb9262cafc9cc6fd48))
* show two panel tools at once and a status bar (T-151) ([8ce7fbe](https://github.com/Oralino/Central-Hub/commit/8ce7fbe6d82df515e3017cd87784a51a1eb8b8bf))
* show what an Antigravity agent says its command does (T-140) ([5ff614a](https://github.com/Oralino/Central-Hub/commit/5ff614af1361ce117be892833b122543a77d682e))


### Bug Fixes

* don't leave Codex broken by a half-published release (T-150) ([d0af6bc](https://github.com/Oralino/Central-Hub/commit/d0af6bcd55f01d0a003f917487f5572a61442f4c))
* don't leave Codex broken by a half-published release (T-150) ([66f0312](https://github.com/Oralino/Central-Hub/commit/66f03126ab8515312b85d8cf04bf3e174664309f))
* don't say a loaded model may not fit (T-151) ([88afcba](https://github.com/Oralino/Central-Hub/commit/88afcba191670646c8ed43bdfd24dd98291f7c35))
* end a rail drag when the app goes away (T-151) ([6942251](https://github.com/Oralino/Central-Hub/commit/6942251dd9156f7b2a328c7dd73835f527fc3604))
* keep approval cards clear, call a step done only when it was, and count a new chat's first write (T-140, T-155) ([782717c](https://github.com/Oralino/Central-Hub/commit/782717cb00b4f0be4016727ab96836350d0234be))
* keep each running Central's browser and approval files apart (T-152) ([28f3520](https://github.com/Oralino/Central-Hub/commit/28f3520eaa66447c79fa81d20e857200b27bfa98))
* keep the window from scrolling as a whole (T-153) ([736a05e](https://github.com/Oralino/Central-Hub/commit/736a05ec333c3cb2b589e481a10a42aadda871a6))
* one total for the context card's figures (T-151) ([84b7174](https://github.com/Oralino/Central-Hub/commit/84b7174de84c32792a12a278a70d13fb0ee2ca20))
* show one approval card in an Antigravity chat, record T-140 and T-154 (T-140, T-154) ([bea628c](https://github.com/Oralino/Central-Hub/commit/bea628c3eaa849e17f65bc5657689f050df9f294))

## [0.1.7](https://github.com/Oralino/Central-Hub/compare/v0.1.6...v0.1.7) (2026-12-23)


### Features

* keep finished subagents and tasks with their reply (T-149) ([cb0dcf8](https://github.com/Oralino/Central-Hub/commit/cb0dcf8ad74a1754051f9983f78404ece21276a0))
