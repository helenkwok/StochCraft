# StochCraft's translations

One catalog per language, `<locale>.tsv`, in craft-i18n's catalog format
(https://github.com/storytold/craft-i18n, `docs/catalog-format.md`): `context TAB English TAB
translation`, `@plural` rows with the language's CLDR plural forms, `{name}` placeholders kept, and
the language's own name in an `@id language.name` row. `crates/ui-egui/build.rs` embeds every file
here into the desktop and browser apps; View ▸ Language lists them.

Each catalog has a row for every string StochCraft's window, menus and desktop shell look up.
`crates/ui-egui/tests/i18n.rs` checks that every label is looked up (pseudo locale) and that every
string passed to `t`, `tf`, `tc`, `tn` or `tnf`, or looked up while the test draws the screens,
has a row in each catalog here; `i18n::tests::catalogs_are_clean` checks that every row parses.
A missing row shows in English.

Not covered here: the keyboard-shortcuts dialog draws its own words (craft-keymap's
`ui::STRINGS`), which belong in craft-i18n's shared `common.tsv`. That catalog is embedded only
when `CRAFT_I18N_DIR` is set at build time (not in CI or the published web app), and upstream it
has only some of those words for some languages, so the dialog is mostly English for now. The
engine's file notes (what StochCraft does not understand in a file) are English too. Its
validation messages are not: the engine stays English (the command line and agents read English)
but sends each message as parts, a template key and the data that fills it, and the window builds
the message from the catalog's row for the key (`i18n::engine_message`). A key the window has no
row for, or a diagnostic without parts, shows the engine's English. The templates are
`stochcraft_model::messages::TEMPLATES`; the few the window words differently ("run" where the
engine says "replication") are in `crates/ui-egui/src/i18n.rs`. The rows are keyed by the English
template, with `{block}`, `{flow}` and the like as placeholders, and the labels of the window's
fields (`“Service time”`) are named in the messages by their own rows.

**Where they come from:**
- Machine-drafted from the plain meaning of the English, then cleaned up by machine.
- Not reviewed by native speakers.
- German and both Chinese catalogs had their simulation terminology checked against published
  sources: Einschwingphase, Verweilzeit, Skalen- and Formparameter; Taiwan usage for `zh-hant`.
- Rows for general interface words (File, Edit, Save As…, Undo…, New, Open…, Light, Dark,
  Keyboard Shortcuts…, the macOS application menu) take the wording of craft-i18n's shared
  `common.tsv` for that language where it has one in the same sense, so StochCraft reads like
  the other Craft apps (see ATTRIBUTION.md). Where a catalog already had its own term, that term
  wins (Keyboard Shortcuts… in German, Spanish and Traditional Chinese); "Units" (a quantity) and
  "Zoom" (the window-size toggle) have their own wording where `common.tsv` means something else.
  Slovak has no `common.tsv`; its rows are StochCraft's own.
- The rows added for issue #39 (shared resource pools, the macOS and Windows menu words, the
  desktop file dialogs, time-unit abbreviations) were machine-drafted from the plain
  meaning of the English, the existing terms of each catalog and `common.tsv`; uncertain domain
  terms (resource pool, needs, by role, priority…) were checked against dictionaries, Wikipedia,
  the EU's IATE term base and simulation literature, never against another product's
  translations.
- The row for "Still inside at the end" (issue #68, entities still inside an element when a
  replication ends) was machine-drafted from the plain meaning of the English and each
  catalog's own word for "inside" in "Mean number inside"; not checked against any other source.
- The rows added for issue #69 (how many replications a result is over, what the means leave
  out, sizing's target share and its 95% interval, the one-replication note in Watch a run) were
  machine-drafted from the plain meaning of the English, reusing each catalog's
  own words for replication, target, share, mean wait, mean time in system, stop condition, time
  limit and 95% interval; not checked against any other source, and not reviewed by native
  speakers. "Met in at least" and "Share of replications" were removed with the sizing field they
  labelled (now "Target share").
- The row for "Time off shift" (issue #88, the share of time a server's units are off shift)
  was machine-drafted from the plain meaning of the English, with the language's everyday word
  for a work shift; not checked against any other source, and not reviewed by native speakers.
- The rows added for issue #90 (energy, energy per part, and the time a server's units spend
  processing, starved, blocked and failed) were machine-drafted the same way, with the "Time …"
  rows phrased alike in each language; "starved" is rendered as time without work (waiting for
  parts). Not checked against any other source, and not reviewed by native speakers.
- The row for "Mean work in progress" (issue #87, the time-average number of parts inside an
  element) was machine-drafted using each language's term for work in process.
  The term comes from Wikipedia's interlanguage links where there was one (bn, ca, de, ja, nl,
  pl), and otherwise from general accounting and operations-management usage. It was not checked
  against IATE, and not reviewed by native speakers. The least certain are lo, ta, te, hi, ka,
  kk, sq and it.
- The rows for the breakdown, transfer and calendar fields and the pool and calendar undo names
  (PR "forms for breakdowns, transfer and calendars") were machine-drafted from
  the plain meaning of the English and each catalog's existing terms (pool, shift, failed, units,
  block): "Breakdowns" and "Time to failure" use the word of that catalog's "Time failed", and the
  undo names follow its "Change Block", "Add Block" and "Remove Block". Where a catalog's
  "Availability" is a reliability ratio (ja, ko, ru, uk, zh-hans, zh-hant, th, lo, cs, sk, lt,
  et), the calendar rows use the everyday word for being available instead. Serbian rows are
  Ekavian. Not checked against dictionaries, Wikipedia, IATE or any other source, and not
  reviewed by native speakers. The least certain are lo, th, ta, te, ka, kk, bn, sq and
  zh-hant ("行事曆" for calendar).
- The rows for the Calendars section of the model page (PR "Calendars section on the model
  page": periods, their repeats, model time 0) were machine-drafted the same
  way, from the plain meaning of the English and each catalog's existing terms, including the
  calendar, pool, shift, availability and arrivals words of the rows above. The weekday
  abbreviations are each language's usual short names, and "On" (before the weekday buttons) is
  rendered as "Days". Not checked against dictionaries, Wikipedia, IATE or any other source,
  and not reviewed by native speakers. The least certain are lo, th, ta, te, ka, kk, bn and sq.
- The rows for a property drawn as text values by shares (PR "product mix: a property drawn as
  text values by shares": Random, Mix, Share, Add value) were machine-drafted
  from the plain meaning of the English, reusing each catalog's word for random (from the
  textbook-queue example) and for share (from "Target share"). Not checked against any other
  source, and not reviewed by native speakers; "Mix" is the least certain.
- The rows for setups and changeovers (PR "setups and changeovers on a task with a resource")
  were machine-drafted from the plain meaning of the English and each
  catalog's existing terms, with "Time setting up" phrased like the other "Time …" rows. The
  manufacturing term for a setup follows Wikipedia's interlanguage links for "Changeover" and
  "Single-minute exchange of die" where they name one (nb Omstilling, sv Ställtid, ja 段取り,
  ru переналадка, zh 换模/换型); elsewhere it is the language's general word for machine set-up
  or preparation. Not checked against IATE, and not reviewed by native speakers. The least
  certain are lo, th, ta, te, ka, kk, bn, sq, ko and vi.
- The rows for ISO 22400-2's OEE elements (PR "OEE availability, effectiveness and setup ratio":
  Planned run time per item, OEE availability, OEE effectiveness, Setup ratio and the hint to set
  a planned run time) were machine-drafted from the plain meaning of the English
  and each catalog's existing terms: the part word of "Energy per part" for "item", the setup word
  of "Setup", and the share or ratio word. "OEE" is kept as the acronym in every language, although
  some Wikipedia articles name a local one (fr TRS, sv TAK, fi KNL, hu TEH, de GAE, cs CEZ, es
  ETE). "OEE availability" uses the availability factor named by the interlanguage links of
  Wikipedia's "Overall equipment effectiveness" where there is one (de Verfügbarkeit, es
  Disponibilidad, fr disponibilité, it disponibilità, nl beschikbaarheid, pl Dostępność, pt
  Disponibilidade, sv Tillgänglighet, fi käytettävyys, hu rendelkezésre állás, cs dostupnost, ru
  Доступность, ja 可動率, ko 가용성, zh-hant 稼動率); where a catalog's "Availability" is a
  reliability ratio and no article exists (uk, sk, lt, et, th, lo) it is the everyday word for
  available, and zh-hans uses 时间开动率 from general mainland TPM usage rather than the
  article's 稼动率. "OEE effectiveness" renders ISO's "effectiveness" literally (Effektivität,
  efficacité, 有効性, результативность…), not the "performance" factor the Wikipedia articles name
  (Leistung, prestatie, performance/desempenho, 性能, производительность, Anläggningsutnyttjande,
  nopeus, teljesítmény, 產能效率), so the row and the hint use the same word as the English. Not
  checked against IATE or the standard's own translations, and not reviewed by native speakers.
  The least certain are lo, th, ta, te, ka, kk, bn, sq, et, lt and zh-hans.
- The rows for ISO 22400-2's quality elements (Quality, Scrap, Rework, Counts against, the
  last-task default, Rework on {id}, their two hints, Quality ratio, Scrap ratio, Rework ratio, OEE
  and the note that OEE counts quality as 100%) were machine-drafted from the
  plain meaning of the English and each catalog's existing terms: the words for Departures, task
  with a resource, flow, part, block and the share or ratio word, and the previous bullet's OEE
  wording. "OEE" stays the acronym. The scrap and rework words come from the quality sections of
  Wikipedia's "Overall equipment effectiveness" interlanguage articles where they name them (de
  Ausschuss and Nacharbeit, nl afkeur and herbewerking, hu selejt and újramunkálás, es desechadas
  and retrabajadas, pt retrabalho) and elsewhere from the language's general manufacturing words
  (fr rebut and retouche, it scarto and rilavorazione, sv kassation, cs zmetky, pl braki, ru and
  uk брак); Wikipedia's "Scrap" and "Rework" articles are about recycling and electronics, so they
  were not used. "Quality ratio" follows the quality factor those articles name where it is a rate
  (de Qualitätsrate, fr Taux de qualité, it Tasso di qualità), so de, fr and it use a rate word
  for all three ratios rather than the "Setup ratio" word; ru, uk and bg say "share of good
  parts" (Доля годных, Частка придатних, Дял на годните) and ja, ko, zh-hans and zh-hant the
  good-part rate (良品率, 양품률, 合格率, 良率), which is the ratio's definition rather than a
  literal "quality". Not checked against IATE or the standard's own translations, and not
  reviewed by native speakers. The least certain are lo, th, ta, te, ka, kk, bn, sq, et and lt as
  before, plus ja 廃棄 and ko 폐기 (which can read as the act of disposal rather than the scrapped
  item), sq Skarto (an Italian loan), hi's "Counts against" (phrased as a question), and pl,
  whose "Udział jakości" keeps the share word although Polish usage tends to say "wskaźnik".
- The rows for takt (PR "takt from a customer demand on departures": the Takt section of a
  Departures block, its demand, period and time-available pickers, the per-shift hint, and the
  Takt time, Demand, Demand met and Cycle time results) were machine-drafted from
  the plain meaning of the English and each catalog's existing words for Departures, task, part,
  run, shift, period, day, week and share. "Takt time" follows the titles of the interlanguage
  articles of Wikipedia's "Takt time" where there is one (ca Temps de takt, de Taktzeit, es and fr
  Takt time, hi टैक्ट समय, ja タクトタイム, nb Takttid, pt Takt Time, tr Takt zamanı), the Wikidata
  labels of that item for zh (节拍时间, and 節拍時間 for zh-hant) and it (takt time), and the
  wording inside related articles for fi (tahtiaika, "Tahtituotanto"), hu (ütemidő, "Akadálytalan
  áramlás"), ko (택트 타임, "공정관리") and vi (thời gian Takt, "Công nghệ dòng nhu cầu");
  everywhere else it is the language's "takt" plus its time word from general lean usage, with no
  source checked (ru Время такта, pl Czas taktu, sv Takttid…), and nl Takttijd and sr Такт време
  keep that form although Wikidata's labels are "Takt time" and "takt tim". English Wikipedia's
  "Cycle time" is the software sense, so its links were not used: "Cycle time" follows the takt
  articles' own words for the manufacturing cycle where they give one (fr temps de cycle, ca temps
  de cicle, nb syklustid, tr döngü süresi, hi चक्र समय from "चक्रिय समय", ja サイクルタイム from
  the article "サイクル・タイム", de Zykluszeit as in German lean usage) and elsewhere is the
  language's cycle-plus-time compound. The bare "Takt" heading is the loanword where the language
  uses one, but ja, ko, lo and th repeat the full takt-time term because the bare loan reads as
  something else (ja タクト is a conductor's baton), fi and hu use their own words (Tahti, Ütem),
  and zh uses 节拍/節拍. "Per" is rendered as the catalog's period word (Zeitraum, Période, 期間,
  Jakso…) because the choices already carry the preposition. "The whole clock" says "all the time"
  rather than the metaphor. "Demand met" is the share of the demand met with the catalog's share
  word, or a fill rate in ja, ko and zh (需要充足率, 수요 충족률, 需求满足率, 需求達成率), and de
  Bedarfsdeckung. ko uses the catalog's 근무조 for shift, but nl says "ploeg" rather than its
  catalog's "werktijd", which does not take "per". Not checked against IATE, and not reviewed by
  native speakers. The least certain are lo and th (whose takt words ເວລາແທັກ and แท็กไทม์ are
  unsourced transliterations), ta, te, bn, ka, kk and sq as before, plus et, lt and the sr and
  sr-latn rows (written in ekavian although those catalogs mix in ijekavian forms).
- The rows for patience (PR "entities that give up waiting": the Patience section of a task, its
  two choices and their hints, the Abandoned mark on a flow, and the Gave up, Share that gave up,
  Mean wait before giving up, Work wasted on those who gave up and Share of work wasted results;
  Work wasted on those who gave up was later renamed Work wasted on jobs that did not finish, see
  the health-check bullet) were machine-drafted from the plain meaning of the
  English and each catalog's existing words for entity, unit, flow, task, service, wait, share,
  mean, work, way out and model, taken from its rows for the Rework mark, "Each entity takes the
  first…", "Mean wait" and "Share of arrivals lost". Where a catalog already tells a unit from an
  entity by a longer word (da and nb ressourceenhed, hi संसाधन इकाई, ka რესურსის ერთეული, ko 자원
  단위, zh 资源单元/資源單元) the hint "once a unit takes it, the entity stays" uses that word, and
  pl, whose entity is "jednostka", says "zasób" as its catalog does.
  "Abandoned on {id}" follows each catalog's
  "Rework on {id}", and the hint naming "the way out marked Abandoned" quotes the same word as the
  mark. Most catalogs use one verb for giving up throughout; id, lt, ru, uk and te say "stop
  waiting" for the checkbox and a leave or withdraw verb for the rest. The queueing term is reneging (in call
  centres, abandonment); the sources checked were Wikipedia's articles on queueing theory, call
  centres, Erlang C and timeouts in their interlanguage versions, which give little: pt
  "desistir e sair do sistema" (hence pt-br desistir, Desistências), ro "părăsesc coada" for
  reneging, es "impaciencia del cliente", el "χαμένων κλήσεων (abandoned calls)", de Erlang C's
  callers who "auflegen" after a while, and a ko article's 포기호 (전화 포기), hence ko 포기. The
  timeout articles' titles give cs časová prodleva, ja タイムアウト, ko 타임아웃, ru Тайм-аут, tr
  zaman aşımı and uk тайм-аут; elsewhere "times out" is the language's plain words for its time
  running out, with "timeout" in brackets where that helps. Everything else is the plain meaning:
  es, ca, gl, it and fr abandon (fr Abandons for the mark), de aufgeben with the mark Abgebrochen,
  nl afhaken, ru and uk "leave" (Ушедшие, Пішли), cs and sk vzdát, pl rezygnować, bs, hr and sr
  odustati, sl odnehati, hu lemond (not "felad", which is also "send" next to the catalog's
  feladat for task), fi luopua, et loobuma, lt pasitraukti, sv, da and nb "give up", tr vazgeçmek,
  zh 放弃/放棄, ja 離脱. The heading "Patience" is the language's word for patience, except ja
  途中離脱, ko 대기 포기, th การเลิกรอ and lo ການເຊົາລໍຖ້າ, where the bare word reads as a virtue
  rather than a setting. "Time before giving up" is reached through a field label in form.rs that
  the catalog test does not scan, so the test does not check its row. Not checked against IATE,
  and not reviewed by native speakers. The least certain are lo, th, ta, te, bn, ka, kk and sq as
  before, plus hu lemond, id menyerah, vi bỏ đi and hi छोड़कर गईं, and the marks that are verb
  forms rather than nouns (da Gav op, nb Ga opp, sv Gav upp, cs and sk Vzdané, uk Пішли), and sr
  and sr-latn, written in ekavian but keeping the catalogs' "Prosječno čekanje" for the mean wait.
- The rows for colour themes (PR "colour themes": Edit themes…, the Themes window and its hint,
  In use, Rename, Save name, the name check, the contrast check and its warning "{text} on
  {background}: {ratio}:1, needs {min}:1", the built-in themes High contrast, Warm and StochCraft,
  and the palette roles Header, Side rail, Canvas, Raised surfaces, Weak text, Borders, Table
  stripes, Accent, Soft accent, Chart hover and the Text on… roles) were machine-drafted from the plain meaning of the English and each catalog's existing words, taken from
  its rows for Text, Light, Dark, Duplicate, Name, Edit, Rename Model and Download charts (PNG):
  the roles that name text contain that catalog's "Text" word, because the warning puts the
  existing "Text" row next to the new ones; Chart and Chart hover use the word of "Download
  charts"; Rename follows "Rename Model"; "Warm" agrees with the catalog's Light and Dark. The
  sources checked were Wikipedia's articles on theme (computing), colour scheme, contrast
  (vision), contrast ratio, sidebar (computing), header (computing) and the HTML canvas element
  in their interlanguage versions, and the W3C's published WCAG 2 translations (ca, da, de, es,
  et, fi, fr, it, ja, ko, nl, no, pl, pt-BR, ru, sk, sv, th, uk, zh-Hans) for success criterion
  1.4.3 "Contrast (Minimum)". They agree with the drafted words (tema/thème/teema, barra lateral,
  thanh bên, 侧边栏/側邊欄, th ความเปรียบต่าง, the WCAG "Kontrast (minimum)" family), except
  that ru and uk use "контраст" in WCAG, hence Высокий/Високий контраст and "minimum requirements
  for contrast" in the contrast check, and ko uses 명도 대비 there. de keeps Farbschemata (de
  Wikipedia's article is "Skin", a narrower thing), and lo uses ຊຸດສີ ("colour set") because
  ທີມ also means team; kk uses Тақырып for theme and calls the header "top bar" (Жоғарғы жолақ) so
  the two don't meet. No article exists for accent colour, high-contrast mode or zebra striping,
  and the header and canvas articles are about data headers and the HTML element, so Header,
  Canvas (mostly "main surface"; ja, ko and zh say canvas), Raised surfaces, Table stripes,
  Accent and Soft accent are the plain meaning only. In languages with cases the warning names
  the background after a dash (in effect "{text} – background ‘{background}’") so neither role name has to
  change form; the ratio keeps "." as the decimal point, as the code formats it, and
  "StochCraft" stays as it is in every language. Not checked against IATE, and not reviewed by
  native speakers. The least certain are lo, th, ta, te, kk, ka, bn and sq, and the calques for
  Raised surfaces, Side rail, Table stripes and Soft accent everywhere.
- The rows for health checks (PR "health check": the Health check section of a task, its checkbox
  Take servers out when overloaded and its hint, the fields Check every, Fails above, waiting per
  working server, Out for (restart) and Keep at least in service, the choice for a job under way
  on a server taken out, Retry elsewhere or Resume after restart, with their hints, and the Units
  taken out by health checks, Mean units in service, Time restarting and Work wasted on jobs that
  did not finish results) were machine-drafted from the plain meaning of the
  English and each catalog's existing words for unit, entity, client, job, queue, wait, mean and
  wasted work, taken from its rows for the patience hint "A client that times out…", "Units that
  several tasks share…", "Each entity takes the first…", "Mean queue length", "Mean number
  inside" and "Work wasted on those who gave up". That last row is gone from every catalog; its
  successor keeps the same words for wasted work. "Time restarting" is phrased like the catalog's
  "Time failed", and the longer unit words (da ressourceenhed, nb ressursenhet, hi संसाधन इकाई, ka
  რესურსის ერთეული, ko 자원 단위, zh 资源单元/資源單元, pl zasób) are kept. "In service" means in
  operation, not being served: de in Betrieb, nl in dienst, sv, da and nb i drift, cs v provozu,
  sk v prevádzke, ru в работе, uk у роботі, ja 稼働, zh-hans 在线, zh-hant 上線; es, ca, gl, pt-br,
  it, fr and tr keep their service word ("en servicio", "in servizio", "en service", "hizmet
  dışı"), as that is the idiom there. Most catalogs use one word for both work and job, so "Work
  wasted on jobs that did not finish" repeats it (es trabajo, it lavoro, cs and sk práce, pl
  praca, id pekerjaan, vi công việc, sq punë); bg, ru and uk say "unfinished service" and nl
  "unfinished bewerkingen" instead, and sl says opravila because "delih" would also read as
  "parts". No catalog had a word for server. The sources checked were Wikipedia's articles on
  load balancing (computing), server (computing), reboot, failover and downtime in their
  interlanguage versions, searched by keyword for the health check, and IATE for load balancing,
  load balancer, health check, server, reboot, restart, retry and out of service. IATE had
  nothing for load balancer or reboot, and for load balancing only fr équilibrage de la charge
  and nl load balancing. Server is the server article's title (bg сървър, el εξυπηρετητής, where
  IATE also has διακομιστής, fi palvelin, hr poslužitelj, sl strežnik, ta வழங்கி, tr sunucu, vi
  máy chủ, ja サーバ, zh 服务器, and server, serveur, servidor, serwer, сервер elsewhere), and IATE
  agrees for the EU languages; zh-hant says 伺服器 (Taiwan usage), id keeps "server" though its
  article says peladen, te says సర్వర్ though its article says పరిచారిక, sq, with no article, says
  server, and lo, with no article, says ແມ່ຂ່າຍ to pair with the catalog's ລູກຂ່າຍ for client. The
  keyword search found the health check named only in the de (Healthchecks), et
  (tervisekontroll), ru (Проверка работоспособности) and zh (健康检查) articles, and those catalogs
  use that term; sk's article keeps the English "health checking", ja's describes keepalive
  monitoring (監視) without a name for it, and IATE has health check only in medical and
  farm-policy senses, which were not used. Elsewhere the heading is the plain "check of the
  state" (Kontrola stavu, Comprobación de estado, Statuscontrole, 상태 검사, …), except the
  unsourced ja ヘルスチェック, uk Перевірка працездатності (ru's term; uk's article has none), and
  the calques fr contrôle de santé, sv hälsokontroll, da sundhedstjek and nb helsesjekk. The load
  balancer is the article's own noun where it has one: de, nl, bs and sk load balancer, fr
  répartiteur de charge, es balanceador de carga, ca distribuïdor de
  càrrega, cs vyvažovač zátěže, hu terheléselosztó, et koormusjaotur, tr yük dengeleyici, ru
  балансировщик, hi लोड बैलेंसर, ja ロードバランサ and zh 负载均衡器. pl system równoważenia
  obciążenia, gl and pt-br balanceador de carga, it bilanciatore di carico, fi kuormantasaaja, uk
  балансувальник навантаження, ko 부하 분산기, el εξισορροπητής φόρτου and nb lastbalanserer are
  formed from their articles' titles, whose text has no noun for the device; bg, bn, da, hr, id,
  ka, kk, lo, lt, ro, sl, sq, sr, sr-latn, sv, ta, te, th and vi have no load-balancing article,
  so their load balancer and health check were not checked against one. Restart follows IATE
  or the reboot article where either has it: de Neustart, fr redémarrage, it riavvio, nl herstart, el
  επανεκκίνηση, fi uudelleenkäynnistys, sl ponovni zagon, sv omstart, da genstart, pt-br
  reinício, ca reinici, ru перезагрузка, uk перезавантаження, ja 再起動, ko 재기동, vi khởi động
  lại, zh 重新启动/重新啟動. es and gl say reinicio where IATE gives rearranque and reanudación, id
  says mulai ulang for its article's "mulai-awal ulang", bn says পুনরায় চালু and cs restart
  where their articles' titles are রিবুট and Reboot, and ka says ხელახალი გაშვება because
  გადატვირთვა (reboot) also means "overloaded". IATE's retry gave es reintentar, el νέα
  προσπάθεια, nl opnieuw proberen and fi yrittää uudelleen, which are used, and its out of
  service gave de außer Betrieb, fr hors service, it fuori servizio, es fuera de servicio and
  retirar de servicio, pt fora de serviço and el εκτός λειτουργίας, also used; the other languages
  have the plain meaning. "Fails above, waiting per working server" is hard to say briefly: most
  catalogs put the "waiting per server in operation" part after a comma or in brackets, and bn,
  hi, hu, ja, kk, ko, ta, te, tr and zh begin with "failure threshold". The colon after "Job under
  way on a server taken out" follows each catalog's "Drag to add:" (fr with a space, zh
  full-width). Check every, Fails above…, Out for (restart) and Keep at least in service are
  field labels in form.rs, which the catalog test's source scan does not see and which none of
  the screens it draws shows (the section opens only for a task with a health check, and no
  example has one), so as far as can be told from reading the test, it does not check their rows.
  Not reviewed by native speakers. The least certain are lo, th, ta, te, bn, ka, kk and sq as
  before, the unsourced health-check words above, the load-balancer nouns formed from titles,
  the "Fails above…" label everywhere, and sr and sr-latn, written in ekavian but keeping the
  catalogs' Prosječan and Vrijeme in the rows that follow "Mean number inside" and "Time failed".
- The rows for chart palettes (PR "chart palettes": Chart colours… in View > Appearance, the Chart
  colours window and its hint, the headings Categorical, Sequential and Diverging, Use for charts,
  Add colour, Remove colour, the colour slots "Colour {n}", Checks, On the light canvas and On the
  dark canvas, All checks pass., the level Fail beside the existing Warning, "{word}: {message}",
  and the seven check messages: contrast with the chart background, a colour that reads as grey, the
  difference for normal colour vision and for red-green colour blindness, the lightness step and a
  ramp that turns back) were machine-drafted from the plain meaning of the English
  and each catalog's existing words, taken from its colour-themes rows: the hint is "Built-in themes
  are read-only. Duplicate one to change its colours." with the palette word in place of the theme
  word; chart and table come from Chart and Export table (CSV); the canvas rows reuse Canvas (mostly
  "main surface"; ja, ko and zh say canvas) with Light and Dark agreeing with it; contrast comes
  from "All text meets the contrast minimums.", and the "needs" word from "{text} on {background}:
  {ratio}:1, needs {min}:1" (fr minimum, hu legalább … kell, tr en az … gerekli), which also gives
  the background word in the catalogs that name the background there after a dash (elsewhere
  background is the plain meaning). In use, Duplicate, Rename, Delete, Name, the name check, Save
  name, Cancel and Warning are the existing rows, unchanged. The palette names (Okabe–Ito, Tol
  bright, ColorBrewer Dark2, Viridis, …) are proper names that the code shows without a lookup, so
  they are not translated. The sources checked were Wikipedia's articles on color blindness,
  congenital red–green color blindness, dichromacy, color vision, color scheme, contrast (vision),
  lightness, colorfulness, categorical variable, palette (computing) and grey in their interlanguage
  versions (the color-blindness and colorfulness articles searched by keyword for red-green and
  chroma), IATE for colour blindness, red-green colour blindness, colour vision deficiency, colour
  vision, lightness, chroma, contrast ratio and colour scheme, and English Wiktionary's translation
  tables for categorical, sequential, divergent, lightness, palette and color blindness. Red-green
  colour blindness is the article's own term where it has one: ca daltonisme vermell-verd, es
  daltonismo rojo-verde, fr daltonisme rouge-vert, it discromatopsia rosso-verde, da rød-grøn
  farveblindhed, nb rød-grønn fargeblindhet, nl rood-groenkleurenblindheid, pl ślepota
  czerwono-zielona, ru красно-зелёный дальтонизм, bs crveno-zelena sljepoća za boje, el αχρωματοψία
  στο κόκκινο-πράσινο, sq verbëri e ngjyrave të kuqe-të gjelbër, tr kırmızı-yeşil renk körlüğü, te
  ఎరుపు-ఆకుపచ్చ రంగు అంధత్వం, vi mù màu đỏ-lục, ko 적록 색각 이상, zh 红绿色盲/紅綠色盲, ja 赤緑 with the title
  色覚異常, bn লাল-সবুজ and hi लाल … वर्णान्धता; de Rot-Grün-Sehschwäche and hu vörös-zöld színtévesztés
  are the titles of their red-green articles, and sv joins its article's röd-grön to IATE's
  färgblindhet. Elsewhere (bg, cs, et, fi, gl, hr, id, ka, kk, lt, pt-br, ro, sl, sr, sr-latn, ta,
  th, uk) "red-green" is joined to the color-blindness article's title, and sk to Wiktionary's
  farbosleposť, as sk has no such article; lo has no article. IATE's one entry covers colour
  blindness and colour vision deficiency together, so the catalogs do not tell them apart. Normal
  colour vision uses the color-vision titles or IATE (de Farbsehen, fr vision des couleurs, es
  visión del color, nl kleurenzien, sv färgseende, da farvesans, fi väriaisti, et värvitaju, ru
  цветовое зрение, uk кольоровідчуття, sr vid u boji, ja 色覚; zh 色觉/色覺 is the plain meaning, as zh's
  title is 彩色视觉). Lightness follows IATE and Wiktionary's colour sense (fr clarté, de Helligkeit, nl
  lichtheid, sv ljushet, da lyshed, fi vaaleus, it chiarezza, el φωτεινότητα) or the lightness
  article (es luminosidad, pt-br luminosidade, et heledus, lt šviesumas, ru светлота, ja and zh 明度);
  uk світлота and ko 명도 are from the text of their colorfulness articles (ko's lightness article is
  titled 밝기), and bg светлота is the plain meaning (Wiktionary gives светлост). Chroma has its own
  word where a source gave one: fr chroma, es and ca croma, tr kroma, et kromaatilisus, id
  kemarakan, de Buntheit (a synonym in de's article), ja, ko and zh 彩度/채도, and from IATE ro cromă,
  el χρωματική ένταση, pl nasycenie and fi värikkyys (in its chrominance entry); gl and pt-br croma,
  it croma, hi क्रोमा and bn ক্রোমা follow es and ca without a source of their own; elsewhere it is
  the saturation word that the colorfulness article is titled with (ru and uk say that is chroma in
  CIELAB), so it may read as saturation. The en color-scheme article describes qualitative,
  sequential and diverging schemes, but none of its five other versions (es, hi, ja, ko, zh) does,
  so the three headings are dictionary words: Wiktionary's categorical (fr catégoriel, it
  categoriale, ro categorial), the categorical-variable titles (de, es, pt, nl, ko 범주형, uk
  категорійна, zh 分类; et calls it kvalitatiivne), Wiktionary's sequential (bg, ca, de, es, fi
  peräkkäinen, ro) and divergent (bg разходящ, cs, fi hajaantuva, hu, ka განშლადი, pl rozbieżny, ru
  расходящийся, zh 发散/發散), agreeing with the palette word where the language inflects for it.
  Palette is Wiktionary's or the palette article's word (it tavolozza, zh 调色板/調色盤, kk палитра) and
  differs from the theme word (de Paletten beside Farbschemata, lo ຈານສີ beside ຊຸດສີ). In languages
  with cases the slot names stay in the nominative, so the messages start "{colour} – …" or "{first}
  and {second} – …", with the dash of that catalog's contrast row (bg, bn, cs, el, et, fi, hi, hu,
  ka, kk, lt, pl, sk, sl, sq, ta and te, ru and uk with "—", and bs, hr, sr and sr-latn where a
  message needs it), so that a message shown after "{word}: " does not pile up colons; tr, which has
  no dash there, uses a colon, and ko, ta and te write "{first}, {second}" so that no particle has
  to follow a number. The limits 3:1, 0.10, 15, 8 and 0.06 keep "." as the decimal point, as the
  code formats the measured values; "{word}: {message}" follows each catalog's colon (fr " : ", zh
  full width), and el uses the ano teleia for the semicolon. "Tell them apart only with labels" is
  an instruction in most catalogs and "can be told apart only by labels" in th and zh. Chart
  colours… is a menu item, which the catalog test's source scan does not see; as far as can be told
  from reading the test, it is checked through the menus the test lays out, as Edit themes… is. Not
  reviewed by native speakers. The least certain are lo, th, ta, te, bn, ka, kk and sq as before,
  the red-green terms formed from titles (et, fi, ka, kk and lt most), the saturation words standing
  for chroma and the unsourced chroma loanwords, the Sequential and Diverging headings everywhere
  (no source uses them for colour schemes), and Fail, chosen per catalog as a status word beside
  Warning.
- The rows for units by shift (PR "server shifts": the choice for a job under way on a server
  going off shift, Finish, then go off or Resume when back on shift, with their hints, and the
  hint of Retry elsewhere in that choice) were machine-drafted from the plain
  meaning of the English and each catalog's existing words. The label, the radios and the hints
  are built on the health-check rows "Job under way on a server taken out:", "Retry elsewhere",
  "Resume after restart", "The connection drops and the client tries again…" and "The entity
  waits on its server…", whose words for server, entity, queue, job and wasted work they repeat,
  and the shift word is the one in the catalog's "Time off shift", "per shift" and "Per shift
  needs a calendar…" rows (de Schicht, fr poste, es and it turno, nl werktijd, pl zmiana, ru
  смена, ja シフト, ko 근무, zh 当班/當班, …). On shift is that word with the catalog's usual
  preposition (de in der Schicht, fr en poste, es and gl de turno, pt-br no turno, ru на смене);
  going off shift is said as "whose shift ends" or "leaves the shift" (de dessen Schicht endet,
  fr quitte son poste, da går af skift, ru у которого кончается смена), and zh uses 下班, a word
  the catalog did not have. The sources checked were Wikipedia's article on shift work in its
  interlanguage versions and IATE for shift work, shift, work shift, on shift and off shift. The
  article exists in de, es, fi, fr, gl, id, ja, ko, nl, nb, pt, ro, ru, sv, tr, vi and zh; its
  titles use the catalogs' words in de Schichtarbeit, es and pt trabajo/trabalho por turnos, fi
  Vuorotyö, fr Travail posté, gl Traballo por quendas, ja シフト勤務, nb Skift- og turnusarbeid,
  ru Сменная работа, sv Skiftarbete, tr Vardiyalı iş and vi Việc làm theo ca, share only a root
  in ko 교대 근무 and zh 輪班工作制 (근무, 班), and differ in ro Muncă în schimburi, id Kerja
  bergilir and nl Ploegendienst, where the catalogs' tură, sif and werktijd were kept for
  consistency with their existing rows (nl has both ploeg, in "per ploeg", and werktijd, in "Time
  off shift"; the new rows follow werktijd). IATE's shift work entry is built on the catalogs'
  words (cs práce na směny, da skiftearbejde, de Schichtarbeit, el εργασία κατά βάρδιες, es and
  pt trabajo/trabalho por turnos, et vahetustega töö, fi vuorotyö, fr travail posté, hr rad u
  smjenama, it servizio a turni, lt pamaininis darbas, pl praca w systemie zmianowym, sk práca na
  zmeny, sv skiftarbete), and nl gives ploegenarbeid; its entries for shift in the work sense
  give da skift, de Schicht, el βάρδια, fi vuoro, it turno di lavoro, nl ploeg, pt turno and sv
  skift. IATE had nothing matching work shift, on shift or off shift, so the on-shift and
  going-off-shift phrases are formed from the catalogs' words and are not sourced. nl says
  "binnen werktijd" for on shift and lets the server end its werktijd, because "uit dienst" is
  already the health check's phrase. In bg, et, fi, ka and tr the on-shift phrase is the same as
  the catalog's "per shift" row (на смяна, vahetuses, vuorossa, ცვლაში, vardiyada), which is
  worth a look. th uses a space where the English has a semicolon, as its catalog has no
  semicolons. Not reviewed by native speakers. The least certain are lo, th, ta, te, bn, ka, kk
  and sq as before, the going-off-shift phrasing everywhere, and sr and sr-latn, written in
  ekavian (smena) though their "Time off shift" row says "Vrijeme van smjene".
- The rows for split outcomes (branch "split-outcomes": the heading Finding, the line "Runs split:
  {low_n} of {n} near {low}, {high_n} near {high}. The mean ({mean}) mixes two outcomes; look at
  each group." under a result whose replications fall into two groups, and "{result} ({element})
  split into two outcomes: see the table below.") were machine-drafted from the
  plain meaning of the English and each catalog's existing words. The runs are called by the
  catalog's word for replications, from "n = k of N: only k of the N replications had a value…",
  "{n} replication · mean {mean} · …" and "One replication of {n}: …" (de Replikationen, fr
  réplications, es and gl réplicas, it repliche, nl herhalingen, fi toistot, et kordused, hu
  ismétlések, sl ponovitve, sq përsëritjet, tr tekrarlar, vi lần lặp, ja and ko 反復実行/반복 실행, zh
  重复运行/重複執行, …), as the English "runs" means the same thing. "{low_n} of {n}" follows those rows' "k
  of N" (von, sur, de, z, od, iš, из, 中, …); mean is the word of the catalog's Mean row and its "·
  mean {mean} ·" row, table that of "Export table (CSV)", and below that of "No connections yet:
  join blocks below.", and the instruction "look at each group" takes the imperative of "Run the
  experiment again to see this result's spread." (de Sie, fr vous, it and ro tu, …). Where a count
  would stand right before a value ("99 1.7"), et, hu, hi, ka, kk, ta and te put a dash between them
  (et also the word for replications) and et, ka and kk say "about {low}", so that no case ending
  follows a number. The third string does not let a verb agree with {result}, as result names
  include plurals and past participles (Entered, Gave up, Units taken out by health checks): the
  replications are the subject instead, after a colon (de, fr, es, ca, gl, it, pt-br, ro, nl, da,
  nb, sv, id, vi, tr) or, in the catalogs that use one for such messages, a dash (bg, bn, bs, cs,
  el, et, fi, hi, hr, hu, ka, kk, lt, pl, sk, sl, sq, sr, sr-latn, ta, te, and ru and uk with "—");
  ja, ko, zh, lo and th need no agreement. The sources checked were Wikipedia's article on
  multimodal distribution, Wiktionary's finding and outcome, and IATE for bimodal, bimodal
  distribution, finding and outcome. The multimodal-distribution article exists only in ca, de, fr,
  ko and uk, and IATE gives bimodal distribution in most EU languages (de bimodale Verteilung, fr
  distribution bimodale, fi kaksihuippuinen jakauma, hu kétmóduszú eloszlás, nl tweetoppige
  verdeling, …); as the English avoids the jargon, neither was used. Outcome is the word Wiktionary
  or IATE gives where it is not the catalog's Result word: fr issue, el έκβαση, hu kimenetel, nl
  uitkomst, ru исход, bs, hr, sr and sr-latn ishod, sv utfall, da udfald, and it esito (IATE); nb
  utfall (as sv), sl izid, lt baigtis, pt-br desfecho, sq përfundim, bn পরিণতি, ta விளைவு and vi kết
  cục are dictionary words for outcome that no source here gave. bg kept резултат, as Wiktionary's
  изход is the catalog's "way out" for entities that give up; de, es, ca, gl, ro, cs, sk, pl, uk,
  et, fi, id, hi, ka, kk, tr, ja, ko, zh, lo, th and te say "two different results" with the
  catalog's Result word or one close to it, which is worth a look. Finding follows IATE's
  audit-finding entries where they have the singular (bg констатация, cs zjištění, el διαπίστωση, fi
  havainto, fr constatation, lt pastebėjimas, nl bevinding, pl ustalenie, pt-br constatação, ro
  constatare, sk zistenie, sl ugotovitev) and Wiktionary (de Befund, it riscontro); es hallazgo, gl
  achado, hu megállapítás (Wiktionary's lelet reads as a find), sv iakttagelse, da iagttagelse, nb
  funn, ru наблюдение, uk спостереження, ka მიგნება, kk тұжырым, hi निष्कर्ष, bn পর্যবেক্ষণ, ta
  கண்டறிதல், te పరిశీలన, sq gjetje, tr bulgu, id temuan, vi phát hiện, th ข้อค้นพบ, lo ຂໍ້ຄົ້ນພົບ,
  ja 所見, ko 발견 사항 and zh 发现/發現 are dictionary words, so the heading means "finding" in some catalogs
  and "observation" or "conclusion" (hi, kk) in others. No catalog had a finding word to reuse. The
  later row "The runs split into two outcomes: {a} of {n} in one, {b} in the other. {count} results
  split the same way, among them {result} ({element}); see the table below.", for two or more
  results that split the same runs, repeats those words; as {count} is filled in without a plural
  form, bg, bs, cs, hr, kk, lt, pl, ro, ru, sk, sl, sr, sr-latn, ta, te and uk put it after a colon
  ("Results split the same way: {count}") so that no noun agrees with it, and the others use a noun
  form right for any number from 2. Not reviewed by native speakers. The least certain are lo, th,
  ta, te, bn, ka, kk and sq as before, the Finding heading everywhere (no source gives it as a
  heading over results), and the third string's word order in ko and ja, where the sentence is split
  in two.
- The rows for the place in the waiting room of a server taken out by a health check ("Place in the
  waiting room of a server taken out:", "Kept while it restarts", "Open to entities" and their two
  hover texts) were machine-drafted from the plain meaning of the English, reusing
  each catalog's own words for waiting room, server, taken out (as in "Units taken out by health
  checks"), failed ("Time failed"), off shift, restart and entities. The English says waiting room,
  as the field that sets it is labelled Waiting room, and so does every catalog (ru and uk, whose
  word is "waiting places", say "among the waiting places"); place is the language's word for a seat
  or slot, and "Kept" and "Open" agree with it. "Take its place" is rendered as occupy, not replace.
  Not checked against any other source. Not reviewed by native speakers. The least certain are lo,
  th, ta, te, bn and ka; kk and hu, whose waiting-room word already holds the word for place; and ja
  and ko, where the choices read as actions (secure, open).
- The rows for service time by property (the task's "Service time by property" checkbox, its
  "Property" field and the heading "Times for particular values" over the rows that give each value
  its own service time) were machine-drafted from the plain meaning of the English,
  reusing each catalog's own words for service time ("Service time"), property ("Properties", "New
  property", "Only when this property changes"), value ("Value", "Values") and, for the heading, the
  wording of the changeover table's "Times for particular changes" with its word for changes
  replaced by the plural of value. "By property" is rendered as "depending on" or "according to" a
  property (de nach, fr selon, fi mukaan, pl według, ru and uk "in dependence on"), not as one time
  per property; ja and ko use the suffix 別, 별 ("by", "per"), and zh says "the service time
  depends on the property". "Property" is the bare noun, definite where the catalog's field labels
  are (sq Vetia). Not checked against any other source. Not reviewed by native speakers. The least
  certain are lo, th, ta, te, bn, ka, kk and sq as before, plus ro "după o proprietate", nl
  "afhankelijk van een eigenschap" and the zh checkbox labels, which read as a statement rather than
  a name.
- The rows for admission limits and entities turned away (the task's "Size of the waiting room:"
  choice of "Fixed", "By calendar" or "Per working server" with a hover text for each, the "Waiting
  room by calendar" table and its "Places" column, and a connection's "Turned away" checkbox,
  "Turned away on {id}" and its hover text) were machine-drafted from the plain
  meaning of the English and the model's own description of each choice, reusing each catalog's own
  words for waiting room ("Waiting room", "Lost (waiting room full)"), by calendar ("Units by
  calendar"), per working server ("Fails above, waiting per working server"), failed, taken out and
  off shift (the health-check and place-in-the-waiting-room rows), place (as in "Place in the
  waiting room of a server taken out:") and lost. "Turned away" follows the form of each catalog's
  "Abandoned" and "Abandoned on {id}" (a participle where that is one, a noun such as fr Refus, el
  Απόρριψη, pl Odrzucenia, ro Respingeri where that is a noun); "This many" is rendered as "so many"
  or "this number" for the number in the Waiting room field. ru and uk, whose waiting-room word is
  "waiting places", say "number of waiting places" for the size. Not checked against any other
  source. Not reviewed by native speakers. The least certain are lo, th, ta, te, bn, ka and kk as
  before; hu Elutasítottak and sq U refuzuan, which mirror a verb form; ja 受入拒否 and ko 거절 for the
  checkbox; and the size word chosen for each label (de Größe, fr Taille, ja 大きさ), which may read
  more naturally as a capacity.
- The rows for the undo names "Size Resources", "Change Estimate" and "Remove Estimate" (PR "small
  UI fixes from #47": the Edit menu and status bar name every change) were machine-drafted from each catalog's own undo names and its "Size the resources", "Three-point
  estimate" and "Change the estimate" rows. "Change Estimate" and "Remove Estimate" follow the
  article, case and verbs of "Change Pool" and "Remove Pool" (so "Remove", not the "Forget" of the
  estimate button), with the catalog's noun for an estimate; sv takes uppskattning from the button
  rather than the skattning of Trepunktsskattning. "Size Resources" is the section title put in the
  form of the other undo names: without an article where they have none (es, gl, it, pt-br, da, nb,
  sv, nl, bg), as a verb where they are one (ru Подобрать ресурсы, uk Підібрати ресурси, from the
  nouns Подбор, Підбір), with ja を決定 and in id's Title Case. Not checked against any other source.
  Not reviewed by native speakers. The least certain are lo, th, ta, te, bn, ka, kk and sq as
  before, ko 자원 크기 정하기 (a verb phrase where the other undo names end in a noun), the re-formed ru
  and uk verbs, and the bg and sv article and noun choices.
- The rows for the accessibility fixes (PR "accessibility quick fixes": the "Control outlines"
  colour role and the "Focused header item" contrast check of the theme editor, "Error: {message}"
  for screen readers, the line under a number field whose text is not a number, the line under the
  live view's Jump to time field, and craft-ui's five number-field messages from "Enter a number" to
  "Number too large") were machine-drafted from the plain meaning of the English
  and each catalog's existing terms: its "Borders" word kept apart from the outline word, its header
  word of "Text on header", its "Error" and the colon of its "{error}" rows, its time word of "Jump
  to time" and its number word of "Number". craft-i18n's `common.tsv` (commit e56d262) has none of
  the five number-field messages in any language, so they are StochCraft's own rows. The messages
  end without a full stop, as the line under the field adds one; that line keeps the field's name
  uninflected ("still" as a verb or adverb, ru and uk with a colon, el with "the field"). "Use one
  kind of digits" means one script of digits, and "grouping marks" are rendered as the thousands
  separator. Not checked against any other source, and not reviewed by native speakers. The least
  certain are lo, th, ta, te, ka, kk, bn and sq as before, the word for a control (fr commandes, nl
  bedieningselementen, tr Denetim, vi điều khiển), and the focus wording of the header item (hu, ta,
  te).
- The rows for balking (the task's "Balking" section and choice, its "Table" and "1/(n + 1)"
  choices, "Joins with probability", "Number waiting" and "Count those in service", a
  connection's "Balked" checkbox, "Balked on {id}" and its hover text, and the "Balked" and
  "Share balked" results) were drafted from the plain meaning of the English, reusing each
  catalog's own words for queue ("Mean queue length"), waiting, probability ("Probability"), lost,
  share ("Share that gave up", "Share of arrivals lost") and flow; "Table" takes the word of the
  catalog's "CSV table" row (sr-latn Tablica, as there). "Balked" and "Balked on {id}" follow
  the form of each catalog's "Abandoned" and "Turned away" rows, and the hover text follows its
  sentence for entities finding the waiting room full. "In service" here means entities being
  served (de In Bedienung, es en servicio, pt-br em atendimento), not the "in service" of units
  in the health-check rows. "1/(n + 1)" is the same in every catalog. For "Balking", zh-hans
  and zh-hant use 止步 and fr Dérobade, which appear to be the queueing literature's terms in
  those languages (a search found them in a Chinese and a French paper on queues; not checked
  further); de, es, it, nl, the Nordic, Slavic, Baltic and the other languages use a phrase
  meaning "not joining the queue" (de Nicht einreihen rather than Abwandern, which German
  teaching material seems to use for reneging). Not reviewed by native speakers.
  The least certain are ja 入列断念 and ko 진입 포기 (coined, no source found), bg Отминаване and
  Отминали, ka, kk, lo, th, ta, te, bn, sq, et and lt as before, sl "Niso se pridružile" as a
  results label, da "Fravalgte køen", el "Μη είσοδος" as a count, and the endings of the
  Slavic, Baltic and Finnish hover texts.
- The rows for issue #146 (problems where they are: the three reasons a number field refuses a
  value, "Run ({n} problem)" and the problems chip as plurals, "More settings" and the "?"
  explanations of Capacity, Service time and Waiting room) were machine-drafted from the plain
  meaning of the English and each catalog's existing terms: the verb of its Run button, the noun
  of its Problems heading (in the singular and plural forms its other `@plural` rows use), its
  Settings word, and its words for a unit and an entity from "A caller on hold: once a unit takes
  it, the entity stays." (so da and nb ressource-/ressursenhed for a unit and enhed for an
  entity, pl zasób and jednostka, hi, ka, ko and zh 资源单元/資源單元 with their resource-unit
  words). The reasons end without a full stop, as the line under the field adds one. Not checked
  against any other source, and not reviewed by native speakers. The least certain are lo, th, ta,
  te, ka, kk, bn and sq as before, and the word for "drawn anew" (a random draw) in each
  explanation of the service time.
- A run (issue #145): the window now calls one pass of the model with its own random numbers a
  run, not a replication. So the rows that count, name or average over replications (the Runs
  field, "{n} runs", "Watching run 1", "% of runs", the split-outcome notes…) use each language's
  noun for a run of a program or model. Where a source supported it, the noun is the word the
  catalog already used for "This run" and "Watch a run". It was checked against outside sources,
  never against another product's translations. IATE has no "simulation run" entry; the IATE ids
  below are its computing-sense entries for a run of a program (1610411 "run, machine run", 771037
  "program run"). Sources:
  - bg изпълнение: Wikipedia "Декоратор (шаблон)", изпълнение на програмата.
  - bs pokretanje: Wikipedia "Runtime", pokretanje programa.
  - ca execució: Wikipedia "Simulació d'ordinador".
  - cs běh: Wikipedia "Řízení projektů" ("100 běhů … každý běh simulace") and "Využití metody
    Monte Carlo ve financích".
  - da kørsel: IATE 1610411; Wikipedia "Computersimulation".
  - de Lauf: IATE 1610411.
  - el εκτέλεση: IATE 1610411, εκτέλεση προγράμματος.
  - es ejecución: IATE 1610411; Wikipedia "Simulación (informática)", la ejecución de la
    simulación.
  - et käivitamine: Wikipedia "TempleOS", "Run: programmi käivitamine". It replaces the catalog's
    käivitus, in "This run" and "Watch a run" too.
  - fi ajo: IATE 1610411; Wikipedia "Simulointi", simulointiajoja.
  - fr exécution: IATE 771037; Wikipedia "Simulation informatique".
  - gl execución: Wikipedia "Cola de prioridade", a execución da simulación.
  - hi रन: Wikipedia "माइक्रो-कैप", सिमुलेशन रन.
  - hr pokretanje: Wikipedia "DOS" and "Virtualni stroj", pokretanje programa.
  - hu futás: Wikipedia "Szimuláció", a szimulációs modell futása. It replaces the catalog's
    futtatás, in "This run" and "Watch a run" too.
  - id eksekusi: Wikipedia "Pemrograman prosedural", eksekusi program. It replaces the catalog's
    jalannya, in "This run" and "Watch a run" too.
  - it esecuzione: IATE 1610411.
  - ja 実行: Wiktionary 実行, its computing sense.
  - ka გაშვება: Wikipedia "ვიდეო თამაში", პროგრამის გაშვება.
  - kk іске қосу: Wikipedia "Жүйелік талаптар", бағдарламаны іске қосу.
  - ko 실행: Wikipedia "컴퓨터 시뮬레이션", 시스템 모델의 실행.
  - lt vykdymas: Wikipedia "Imitacija", imitacinio modelio vykdymas.
  - nb kjøring: Wikipedia "Geoteknisk bæreevne", flere kjøringer.
  - nl uitvoering: IATE 771037, programma-uitvoering.
  - pl uruchomienie: Wikipedia "Multisymulacje", każde kolejne uruchomienie symulacji.
  - pt-br execução: IATE 1610411; Wikipedia "Simulação de eventos discretos", "cada replicação
    representa uma diferente execução completa do modelo".
  - ro rulare: Wikipedia "Modelul unui sistem" (o rulare unică a simulării) and "Populația minimă
    viabilă" (30 din 100 de rulări).
  - ru запуск: Wiktionary запуск; Wikipedia "Симулятор" for the verb.
  - sk beh: Wikipedia "C (programovací jazyk)", beh programu.
  - sl zagon: Wikipedia "Mozilla Firefox", zagon programa.
  - sq ekzekutim: Wikipedia "Destruktorët", ekzekutimi i programit.
  - sr and sr-latn покретање/pokretanje: Wikipedia "Логичка симулација".
  - sv körning: IATE 1610411.
  - te అమలు: Wikipedia "కంప్యూటర్ ప్రోగ్రామ్".
  - th การรัน: Wikipedia "SimPy", รันแบบจำลองหลายครั้ง. The source has the verb; the noun is its
    การ- form.
  - tr çalıştırma: Wiktionary çalıştırma; Wikipedia "Simülasyon", programı çalıştırmak.
  - uk запуск: Wikipedia "Цифрове моделювання", процес запуску моделі.
  - vi lần chạy: Wikipedia "Mô phỏng", các lần chạy.
  - zh-hans 运行 and zh-hant 執行: Wikipedia "计算机模拟" in its mainland and Taiwan forms, 一次系统模型的运行
    and 一次系統模型的執行.

  bn, lo and ta are unresolved and keep their word for replication. No source gave a clear noun
  for a run: bn's রান and lo's ການປະມວນຜົນ are not found in that sense, and ta Wikipedia has only
  the verb இயக்கு. Several of the nouns above literally mean starting or launching a program (bs,
  hr, sr pokretanje, sl zagon, kk, ka, pl uruchomienie, ru and uk запуск, et käivitamine). They
  were kept because the sources use them for running a program or a simulation. The rest of each
  row keeps the catalog's own wording. Not reviewed by native speakers.
- The decision block's help sentence (issue #145: "An entity takes the first flow whose condition
  holds…") was drafted from the plain meaning of the English, with each catalog's own words for
  entity, flow, condition and probability. Not checked against any other source, and not reviewed
  by native speakers.
- The key measures (issue #147: "Key measures", "Up to 4 per block, rounded to what the interval
  supports", "All measures ({n} more)") use each catalog's own words for metric, block and
  confidence interval. The word for rounding a number is from Wiktionary "round off" (sense 4,
  mathematics; revision 95488408) in bg закръглявам, de runden, es redondear, fr arrondir,
  gl redondear, ja and zh-hans/zh-hant 四捨五入/四舍五入, ko 반올림, pl zaokrąglać, pt arredondar and
  ru округлять. Wiktionary lists no word for that sense in the other 32 catalogs, whose
  rounding word was drafted from the plain meaning of the English and is not yet checked against
  a source (least certain: lo ປັດເສດ, ta, te, bn). Not reviewed by native speakers.
- "How sure are these numbers?" (issue #147, ten strings: the trust line, its fixes and what is
  settled) was drafted from the plain meaning of the English, with each catalog's own words for
  run (and its plural forms, from the catalog's "{n} runs" row), warm-up, metric and confidence
  interval. Percentage point is the usual term in each language as far as known; it is not checked
  against a source. Not reviewed by native speakers.
- The findings and the two default charts (issue #147, sixteen strings: "What the run found",
  the three finding sentences, "Where an entity's {total} in the system goes", "Waiting before
  {block} over the run" and their labels) were drafted from the plain meaning of the English, with
  each catalog's own words for entity, block, run, warm-up and confidence interval. Not checked
  against a source, and not reviewed by native speakers.
- The rows for results kept after an edit (issue #148: "Out of date:", "the model has changed since
  this run.", "Run again", "· out of date") were drafted from the plain meaning of the English, with
  each catalog's own words for run, model and Run. Not checked against a source, and not reviewed
  by native speakers.
- The rows for comparing with a baseline (issue #148, thirty-one strings: Keep as baseline, the
  table of baseline and now, the verdicts and the sentences of "What the change did") were drafted
  from the plain meaning of the English, reusing each catalog's words for run, seed, key measures,
  95% interval, points for a share and "more than chance would explain". Baseline, paired,
  verdict, on and off had no earlier row and are this draft's own choice (de "Referenz", fr
  "référence", ja "ベースライン", zh-hans "基线", zh-hant "基準"). "{value} points" is abbreviated
  in cs, sk, pl, sl, hr, bs, sr, sr-latn, ru and uk, so a number of any size takes it. Serbian
  Cyrillic is transliterated from the Latin. Not checked against a source, and not reviewed by
  native speakers; the least certain are ka, kk, ta, te, bn, lo and th.
- The rows for "Changed since the baseline" (issue #148, thirteen strings: added, removed, renamed
  and disconnected blocks, a field changed from one value to another, on and off, Pool) were
  drafted the same way, with each catalog's words for block, pool and model; "Connected {from} to
  {to}" already had a row and was reused. Not checked against a source, and not reviewed by
  native speakers.
- The rows for the Help panel (issue #149, fifty-seven strings: its glossary of twenty-six terms
  with their definitions, the five Getting started steps, the panel's labels and the Help menu's
  items) were drafted from the plain meaning of the English. Each glossary term takes the
  catalog's own wording for the label it explains (Block, Units, Waiting room, Warm-up,
  Utilisation…), and every definition uses the catalog's existing word for entity (de "Entität",
  fr "entité", ja "エンティティ", zh-hans "实体"). Where that word also means a resource unit (da,
  nb, pl, hi, ka) the definitions say "resource unit" for the unit. Blocked, Starved and Settled
  are cut down from the catalog's "Time blocked", "Time starved" and "…are settled". Not checked
  against a source, and not reviewed by native speakers; the least certain are lo and ka, then
  th, ta, te, bn, kk, sq, sr and sr-latn.
- The rows for the start page (issue #149, forty-six strings: "What do you want to find out?",
  the question filters, industries, proof tags, the examples' questions and what each teaches, and
  the three ways in) were drafted from the plain meaning of the English, reusing each catalog's
  words for canvas, waiting room, breakdown, shift, energy per part, Getting started, Open and
  Open Recent. "Schmitt et al. 2026" is kept as cited, with "Case" translated. "See all {n}
  examples" reads "all examples ({n})" where a number would need a plural form (ru, uk, pl, cs,
  sk, sl, hr, bs, sr, sr-latn, lt, ka, kk). Not checked against a source, and not reviewed by
  native speakers; the least certain are lo, ka, kk, ta, te, bn, sq, et and lt, and the words for
  bottleneck and press.
- The rows for five new examples (issue #149: coffee counter, emergency triage, call centre, weld
  and paint line, web service with health checks; their titles, descriptions, questions and what
  each teaches) were drafted the same way, reusing each catalog's words for health check, taken
  out, server, waiting room, breakdown and nurses. "80%" is kept as written, against local
  typography in fr, tr and hu. Not checked against a source, and not reviewed by native speakers;
  the least certain are lo, ka, kk, ta, te, bn, hi, sq, et and lt, and the names of the triage
  classes and of call-centre agents.
- The rows for the guided first model (issue #149, thirteen strings: "Show me", the callout's
  title and close button, "Done", and the seven instructions it gives) were drafted from the plain
  meaning of the English. Each instruction quotes the catalog's own labels for the controls it
  names (Arrivals, Departures, Task with a resource, Add a flow to…, Results, Run, Help ▸ What the
  Results Mean), and takes the catalog's word for Properties for the panel the English calls the
  inspector. "Show me" and "Done" are new words in every catalog. Not checked against a source, and
  not reviewed by native speakers; the least certain are lo, ka, kk, hi, hu, ta, te, bn and sq
  (whose catalog mixes formal and informal address), and the word for the connect dot.
- The rows for the Analysis view's parameter labels (issue #47, four strings: "{block}: mean
  service time", "{block}: mean time between arrivals", "{block}: mean duration" and "{block}:
  waiting room", which reached the interface through a table the catalog check could not see)
  were drafted from the plain meaning of the English. Each is the
  catalog's own "{block}: units" pattern (its colon and spacing, fr "{block} :", zh "{block}：")
  with the catalog's rows for Service time, Time between arrivals, Duration and Waiting room,
  lower-cased where the language does not capitalise nouns, and its word for the mean as an
  adjective (de "mittlere", fr "moyen", ja "平均", hi "माध्य"). Not checked against any other
  source, and not reviewed by native speakers. The least certain are lo, th, ta, te, bn, ka and
  kk as before, and ko 평균 길이, which keeps the catalog's 길이 for Duration.
- The rows for the conveyor in the window (M5.1, PR 4: Conveyor, Mean time on the conveyor, Length,
  Accumulating, Item length, Gap, Length unit, the six length units, the hover on Accumulating and
  the glossary entry) were machine-drafted from the plain meaning of the English
  and each catalog's own rows for conveyor (its word, capitalised), Speed, Entity and Time
  blocked. "Pitch" (the item length plus the gap) is the language's word for a step or spacing
  along a belt, and "Accumulating" its word for building up or queuing; both are guesses, as no
  standard term was checked. The unit names are the languages' usual words for millimetre to foot;
  Serbian rows are Ekavian. Not checked against any other source, and not reviewed by native
  speakers. The least certain are lo, th, ta, te, ka, kk, bn, hi and sq, and in every language
  the words for pitch and Accumulating.

- The rows for the Capacity view (thirty-one strings: the column headings Station, Kind, Service, Load,
  Status and the two simulated ones, the target field and its error, the four status words, the
  bottleneck line, the "not known before a run" and "no exact formula" headings, the note on how
  utilisation is counted, and the hover and link texts) were drafted from the plain meaning of the
  English, reusing each catalog's own words for utilisation, arrivals, units, mean wait, service
  time and queue where it has them. "Load" (utilisation over availability) is kept apart from
  "Utilisation" in every language. "Status" words (fine, congested, unstable, unknown) and
  "Bottleneck" are new words in every catalog. The engine's reasons shown under the table are the
  engine's English for now. Not checked against a source, and not reviewed by native speakers; the
  least certain are lo, th, ta, te, bn, ka, kk, hi, sq, et and lt, the use of "Service" as the
  column for the mean service time, and the word for congested in el, hu, tr and fi.

- The rows for the 3D view (the tab "3D", its accessible name and the line of mouse hints) were
  machine-drafted from the plain meaning of the English; the tab's "3D" stays "3D" in
  every catalog. Not reviewed by native speakers. The least certain are lo, th, ta, te, ka, kk,
  bn, hi and sq, and in every language the words for orbit (turn the view around the model) and
  pan (slide the view sideways).
- The rows added for the Dashboard panel (M5.4: its name, "Throughput", the tiles' titles, empty
  states, tooltips and descriptions) were machine-drafted from the plain meaning
  of the English, reusing each catalog's own words for utilisation, conveyor and 95% interval
  where it has them. "Throughput" (items through the model per unit of time), "Idle" (a
  resource's time with nothing to do, kept apart from "starved" and "off shift") and "Dashboard"
  (a panel of tiles, often kept as a loanword) are the words most open to a better choice. Not
  checked against any other source, and not reviewed by native speakers; the least certain are
  lo, th, ta, te, bn, ka, kk, hi, sq, et and lt, and the count nouns after "{n}" ("items",
  "more") in languages that inflect them by number (pl, cs, sk, sl, hr, bs, sr, ru, uk, lt, lo):
  the rows are not plural rows, so the form after a count may be wrong for some counts.
- The rows for the About box's font credits and licence list ("Fonts", the sentence naming
  THIRD-PARTY-LICENSES.html and the link "Full list of third-party licences") were
  machine-drafted from the plain meaning of the English, with each catalog's
  own word for "licence" where it has one (from "Licensed under the MIT License...") and the
  everyday word for a font on a computer; "third party" is rendered as the language's
  ordinary business term. Not checked against any other source, and not reviewed by native
  speakers. The least certain are lo, th, ta, te, bn, ka, kk, hi and sq.
- The rows added for the run bar (M5.5 U1: Reset, As fast as possible, Pause at, Halve Speed,
  Double Speed) were machine-drafted from the plain meaning of the English,
  reusing each catalog's own words for pause, speed and run ("Pause at" follows the catalog's
  Pause; "Reset" is the usual word for returning to the start, or "back to the start" where
  the language has no short one). Not checked against any other source, and not reviewed by
  native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi, sq, et and lt.
- The row for a chart export that does not fit ("The charts are taller than the window...")
  was machine-drafted from the plain meaning of the English, with each
  catalog's own words for chart, window and export. Not checked against any other source, and
  not reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi and sq.

- The rows added for issue #145 (the window's validation messages, each naming a block and saying
  how to fix it; the labels "Angle", "Failed", "Lost", "Off shift", "Processing", "Radius",
  "Rise", "Speed empty", "Speed loaded", "Turns" and "Unload"; four glossary definitions, for
  "Gave up", "Balked", "Turned away" and "Lost") were machine-drafted, in groups
  of languages, from the plain meaning of the English and each catalog's own existing words for
  block, flow, waiting room, entity, run and the labels the messages quote, which are the
  catalog's rows for those labels. The rows whose English changed, so that one word names one idea
  ("Gave up" where the flow tick said "Abandoned"; "entities" where the dashboard said "items";
  "waiting room" where a hint said "queue"; "block" where a hint said "element"), had their
  existing translations adapted. Not checked against any other source, and not reviewed by native
  speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi, sq, et and lt, and the
  messages' sentences generally, which are long and were drafted to read as instructions in each
  language.
- The row for a save refused because the model changed while the Save dialog was open ("The
  model changed while choosing where to save it, so it was not saved. Save again.", issue #222)
  was machine-drafted from the plain meaning of the English, with each
  catalog's own words for model and save (its rows for "Save" and "Save Model"). Not checked
  against any other source, and not reviewed by native speakers; the least certain are lo, th,
  ta, te, bn, ka, kk, hi and sq.
- The rows for sequential runs (issue #224: How many runs, its targets and most runs, why the runs
  stopped, also for a run watching one named result, the results not yet within the target,
  results the same in every run, the left
  rail's "then more until precise enough", and the ± as estimated precision) were machine-drafted
  from the plain meaning of the English, with each catalog's own words for run,
  key measure, settled, target and mean, and its own wording of the 95% interval note. Not
  checked against any other source, and not reviewed by native speakers; the least certain are
  lo, ka, ta and te, the case endings in sl, uk and pl, and the particle after a name in ko. "Cannot be known to a share of
  itself" is reworded in each language as a precision given as a share of the mean.
- The rows for starting contents (issue #225: the "Inside at the start" field and result, its
  one-line explanation, and the three messages for starting contents on a block that does not
  exist, cannot hold them or holds fewer) were machine-drafted from the plain
  meaning of the English, with each catalog's own words for entity, run, unit, waiting room,
  task and batch, and "inside" phrased like its "Still inside at the end" (de and pt-br "im
  System" and "no sistema"; fr "présents"). Not checked against any other source, and not
  reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi and sq, and
  the case endings in sl, lt, uk and ru.
- The rows for six more examples (a bank with an ATM, hospital beds, a machine repair crew,
  inspection with rework, a project's finish date and "Same mean, different spread": their
  titles, one-line descriptions, questions and what they teach) and the "Projects" industry were
  machine-drafted from the plain meaning of the English, with each catalog's own
  words from the earlier example cards (queue, wait, busy for a share of the time, parts turned
  away, Rework, Breakdowns, spread) and its own handling of "%" and punctuation. The book title
  and the authors' names stay in English and Latin script; the ATM is each language's everyday
  word for it. Not checked against any other source, and not reviewed by native speakers; the
  least certain are lo, ta, te, th, bn, ka, kk, sq, gl, ca, lt and et, and in every language the
  long rows on rework ("far more than in proportion") and on the project. For patients turned
  away, some catalogs use a different verb from the one for rejected parts (pl, bg, el, ru, uk).
  The row for "Checked against probability theory" (the project card's proof) follows each
  catalog's "Checked against queueing theory" row with its word for probability theory in place
  of queueing theory; the same caveats apply.
- The rows for Monte Carlo models in the window (ROADMAP M4.1, part 2: the Model and Results tabs
  of a Monte Carlo model, its inputs, correlations, outputs, targets, trials and sampling, the
  findings in words, File ▸ New Monte Carlo Model and the project budget example) were
  machine-drafted from the plain meaning of the English, reusing each catalog's
  own words for run, seed, mean, target, interval, percentile, share and distribution. "Trial" is
  a word other than the catalog's "run" (most catalogs build it from their existing "Trials" row;
  de, da, fi, nl, nb, pl, pt-br, ro, sk, sl, lt and bs say "iteration"); "Latin hypercube
  sampling" and "rank correlation" are the statistics terms as remembered or rendered literally,
  not checked against Wikipedia or IATE; "Monte Carlo" is kept as a name (蒙特卡洛 in zh-hans,
  蒙地卡羅 in zh-hant). Not checked against any other source, and not reviewed by native speakers.
  The least certain are lo, ta, te, th, bn, ka, kk, sq and hu (its odds wording), da's literal
  "Latin hypercube" term, the input and output words of ru, sv, nb, ka and kk, and in sr and
  sr-latn the new rows are Ekavian beside older rows that are partly Ijekavian.
- The row for a closed model whose entities are stuck (issue #235: "The entities going round
  the closed model are stuck…") was machine-drafted from the plain meaning of the English, with
  each catalog's own words for entity, model and run, and its phrasing of "of {came} created or
  inside at the start", from its "No entity left the model…" row. The words for block, closed
  and loop were compared with the catalog's other rows (the machine repair crew's card, "A
  closed loop…") in zh-hans, zh-hant, ja, ko, th, vi, lo, hi, bn, ta, te, ka, kk, tr and id
  only. Not checked against any other source, and not reviewed by native speakers; the least
  certain are lo, th, ta, te, bn, ka, kk, hi and sq.
- The rows added after review of the Monte Carlo window (why an interval is withheld when every
  batch gave the same share, the name-already-taken message, the line saying how many trials or
  batches a ± is across) and the reworded Latin hypercube help text were machine-drafted from the plain meaning of the English, reusing each catalog's own words for
  interval, batch, trial, input, output and Latin hypercube sampling (from its "No interval: too
  few batches of trials for one." and "New input" rows, and the help text's earlier translation
  for the batch sentence). "Equally likely strata" is the least certain term. Not checked against
  any other source, and not reviewed by native speakers; the least certain are lo, th, ta, te,
  bn, ka, kk, hi and sq.
- The rows for four more examples (a polling place, a mass vaccination hub, Penny Fab and a
  prison population: their titles, one-line descriptions, questions and what they teach) and
  the "Public services" industry were machine-drafted from the plain meaning of
  the English, with each catalog's own words from the earlier example cards (machine, queue,
  wait, busy, run) and its own handling of "%" and punctuation; decimals keep the point, as
  every catalog's rows do. Book and journal titles, authors' names and "Penny Fab" (the name of
  a textbook example) stay in English and Latin script. Little's law follows each catalog's
  row on it ("Little's law does not hold at {block}…"). No catalog had a row for work in
  process, chapter or offenders, so those words are each language's own choice:
  work in process as the manufacturing term (de "Umlaufbestand", fr "en-cours", ja "仕掛品",
  zh "在制品"), and petty and serious offenders as those of minor and serious offences. Not
  checked against any other source, and not reviewed by native speakers; the least certain are
  lo, ta, te, th, bn, ka, kk, hi, el, fi and sq, the work-in-process and Little's-law terms in
  most of them, and the long rows on the hub and the prison in every language.
- The rows for which inputs matter in the Monte Carlo results (ROADMAP M4.1, part 3a: the
  heading, the sentence naming the input an output depends on most, the tornado chart's caption
  and "Base {value}", and the two notes on correlated inputs) were machine-drafted from the plain meaning of the English, reusing each catalog's own words for input,
  output, percentile (its "95th percentile" and "Percentile" rows, with its ordinals for 10th
  and 90th), rank correlation and correlated (from its "Inputs", "Rank correlation" and
  "Correlations" rows). "Median" and "base value" had no row in any catalog, so they are each
  language's own choice (the statistics term as remembered, not checked against Wikipedia or
  IATE). Not checked against any other source, and not reviewed by native speakers; the least
  certain are lo, th, ta, te, bn, ka, kk, hi, sq and hu (its percentile ordinals and "a(z)"
  articles), the ordinals for 10th and 90th in ka, kk, sq and el, and the sentence "it goes
  from … to … as … goes from its 10th to its 90th percentile" in every language.
- The rows for the shares of the spread in the Monte Carlo results (ROADMAP M4.1, part 3c: the
  button "Work out each input's share of the spread" and its "{n} evaluations of the model", the
  reason a model with correlated inputs has none, the columns "Alone" and "With interactions",
  the sentence "{input} alone explains about {share} of the spread in {output}.", the interval on
  hover, the note on the two columns, and the progress in the status bar) were machine-drafted
  from the plain meaning of the English, reusing each catalog's own word for
  inputs (from its "Inputs" and "Which inputs matter" rows). "Correlated", "independent",
  "evaluation" and "interval" are each language's own choice, not looked up in the catalogs
  (the 95% interval rows of other strings were not compared). "Spread" is each language's own word (the statistics term for variation or dispersion as
  remembered, so de "Streuung", fr "dispersion", ru "разброс", ja "ばらつき", zh "离散程度"; not
  checked against Wikipedia or IATE), and "Alone" and "With interactions" the terms for an
  effect on its own and with interactions (de "Wechselwirkungen", fr "interactions"). "Alone"
  agrees with the input's gender where the language has one (feminine in the Romance ones, as
  "entrada" and "entrée" are). Not checked against any other source, and not reviewed by native
  speakers; the least certain are lo, th, ta, te, bn, ka, kk, sq, et, lt and sr, the word for
  "spread" in all of them, and the grammatical case of the input's name in the sentence in the
  Slavic, Baltic, Finnic, Georgian and Turkic ones (hu words it so that no suffix is needed).
- The rows for the two new samplings of the Monte Carlo window (ROADMAP M4.1, part 2b: the
  choices "Antithetic pairs" and "Quasi-random (Sobol)", the sentence under each, the
  "antithetic sampling" and "quasi-random (Sobol) sampling" phrases of the run's line, the two
  sentences of "How sure are these numbers?" for pairs and for Sobol batches, the two lines
  saying a run was rounded up to whole pairs or batches, and the line for an interval across
  fewer pairs than the run has, and the two reasons an interval across pairs is missing,
  "every pair gave the same share" and "too few pairs of trials", made from the catalogs' own
  rows for batches with each language's word for pair) were machine-drafted, one agent for each
  quarter of the languages, from the plain meaning of the English, reusing each catalog's
  own words for trial, input, sampling, batch, half-width, interval and "independent" (where
  a catalog says "trials" in one row and "iterations" in another, the "Trials" row's word is
  used). The plural forms are avoided: the count is given as "(pairs: {n})" and
  "(batches: {n})". "Antithetic" and "quasi-random" are mostly each language's calque or
  transliteration, and "pair" and "draw" each language's everyday word, none checked against any
  other source or reviewed by native speakers; the least certain are bn, hi, ka, kk, ko, lo, sq,
  ta, te, th and vi, and the fit of the grammar around "{n}" in the highly inflected ones.
- The rows for control variates in the Monte Carlo window (ROADMAP M4.1: the "Controls" row of
  an output with its "Add a control" menu, the expected mean typed for an output control, the
  hint, the "Controlled mean" row and the lines under a finding saying which controls an output
  has and how much narrower they made its interval, that they did not help or made it wider, why
  there is no controlled result, and that a stated mean is far from the trials') were
  machine-drafted from the plain meaning of the English, reusing each catalog's
  own words for input, output, mean, interval, trial and correlation. The word for the control is
  each language's usual one for a control (check) quantity, in German and Dutch the compounds
  Kontrollgröße and controlevariabele; none was checked against any other source or reviewed by
  native speakers. The least certain are lo, th, ta, te, bn, hi, ka, kk, sq, et and lt, and the
  grammar around the percentages in the highly inflected languages.
- The rows for system dynamics models in the window (ROADMAP M4.2, part 2a: the Model and
  Results tabs, the kinds stock, flow and auxiliary, the sentences on where a stock ends and the
  median and percentiles it ends between, the chart's caption and tooltips, the table's column
  heads, the line on how the model is changed, the refusal of a run too large for the window, the file dialog's filter and
  the "Product adoption" example with its card) were machine-drafted from the
  plain meaning of the English, reusing each catalog's own words for run, seed, mean, median,
  percentile, time and flow. "Stock" (a level that fills and drains) is each language's word for
  a stock of goods or a reserve, and "auxiliary variable" its calque; the 5th and 95th
  percentile follow the catalog's own wording of "95th percentile". They were not checked
  against any other source or reviewed by native speakers; the least certain are bn, hi, ka, kk,
  lo, sq, ta, te, th and vi, the words for stock and auxiliary in all of them, and the case of
  the numbers around "between {low} and {high}" in the highly inflected ones.
- The rows that replaced "9 runs in 10" in those sentences (the sentence on where a stock ends,
  the chart's tooltip and its caption: the median, "its 5th to 95th percentiles at the end are
  {low} and {high}", "5th to 95th percentile, at each saved time") and the Model tab's line
  on changing the model with commands from an agent or the command line (ROADMAP M4.2, saving)
  were machine-drafted from the plain meaning of the English, reusing each
  catalog's own words for median, mean, percentile, run, time and the earlier rows' wording; not
  checked against any other source or reviewed by native speakers. "Agent", "command line" and
  "canvas" are each language's everyday computing word or calque; the least certain are bn, hi, ka,
  kk, lo, sq, ta, te, th and vi.
- The three rows added when a controlled chance was reworded (ROADMAP M4.1: "The estimated
  chance that {output} is more than / less than {value} is {percent}.", used where a controlled
  chance would otherwise read as a count of trials, and "Their interval has no width, which no
  estimate has, so the plain result stands.") were machine-drafted from the
  plain meaning of the English, reusing each catalog's own words for chance, interval and result;
  placeholders checked by script; not checked against any other source or reviewed by native
  speakers. The least certain are bn, hi, ka, kk, lo, sq, ta, te, th and vi, and the case of the
  numbers around {value} and {percent} in the highly inflected languages.
- The row added when a file read in the background arrived after another model had been opened
  ("Did not open {file}: a different model was opened in the meantime") was machine-drafted
  from the plain meaning of the English; placeholders checked by script; not
  checked against any other source or reviewed by native speakers. The least certain are bn, hi, ka, kk, lo, sq,
  ta, te, th and vi.
- The rows for the system dynamics diagram (the Diagram tab: the tools Select and Link, the Initial
  value field, the hint under each tool, the status messages for a move, an addition, an edit, a
  removal and a link, the undo names "Add Variable", "Edit Variable", "Remove Variable",
  "Simulation Settings" and "Change Diagram", and the reworded note at the top of the Model tab)
  were machine-drafted from the plain meaning of the English, reusing each
  catalog's own words for stock, flow, auxiliary, diagram, equation and unit and its casing for the
  undo names of blocks; placeholders checked by script; not checked against any other source or
  reviewed by native speakers. The least certain are bn, hi, ka, kk, lo, sq, ta, te, th and vi.

- The four rows added when Monte Carlo results stopped claiming more than the trials show
  (ROADMAP M4.1: "{output} changes most with {input}: …", which replaced "{output} depends
  most on {input}: …" because the swing is the change between the 10th and 90th percentile
  endpoints, not a share of the spread; "No variation was observed, so there is no interval for
  the mean; …"; "They narrowed the interval by {percent}, but a mean given for a control is far
  from the trials' mean, so the plain result stands."; and "The output does not move in one
  direction with {inputs} (…), so the swing understates the effect.") were machine-drafted from the plain meaning of the English; placeholders checked by script; not
  checked against any other source or reviewed by native speakers. The least certain are bn,
  hi, ka, kk, lo, sq, ta, te, th and vi, and the case of the numbers around {low}, {high} and
  {percent} in the highly inflected languages.
- The rows for validation against observed data (issue #226: the Observed data section of the
  model page and its hint, Add an observed value, Observed value, Checked as, Its 95%
  half-width, the undo names Add, Change and Remove Observed Value, the results' Checked against
  observed data and its sentences "{result} ({block}): observed {observed}, simulated
  {simulated}.", "… must be at most / at least {bound} …" and "Simulated minus observed:
  {difference}.", the verdicts Agrees, Differs, Passes, Fails, Can't tell yet: more runs would
  decide and No result, and the validation message for observed data of a block that does not
  exist) were machine-drafted from the plain meaning of the English, reusing
  each catalog's own words for block, result, run, at most, at least and remove; "observed" is
  the language's word for what is seen or measured in the real system (not "monitored"), and
  "simulated" its word for what the model gives. Placeholders were checked by script against the
  English. "Checked as" and "Its 95% half-width" are only read out by assistive technology and
  as a field's name. Not checked against dictionaries, Wikipedia, IATE or any other source, and
  not reviewed by native speakers. The least certain are lo, th, ta, te, bn, ka, kk and sq, and
  the verbs for "passes" and "fails" (a bound met or violated) in the languages that have no
  short one (fi, hu, et, lt, nb, da, sv).

- The rows for the tolerance of an observed value (issue #226, after review: Tolerance (0 for
  none), Agrees within ±{tolerance}, No difference detected and its note "This is not evidence of
  agreement: set a tolerance to test for it.", and Inconclusive at current precision) were
  machine-drafted the same way, with each catalog's existing words for tolerance-free comparison
  left to the plain meaning ("tolerance" is the language's engineering word for a permitted
  deviation); placeholders were checked by script. They replace "Can't tell yet: more runs would
  decide" and "Agrees" in the code; those rows stay in the catalogs unused. Not reviewed by
  native speakers; the least certain are lo, th, ta, te, bn, ka, kk and sq.

- The rows for the example "Arrivals that keep their distance" (its title, one-line description,
  question and what it teaches) were machine-drafted from the plain meaning of the English, with
  each catalog's own words for arrival, server, queue, wait and Poisson from the earlier example
  cards; "Riemann zeta function" and "Poisson" are written as each language writes the names. Not
  checked against any other source and not reviewed by native speakers; the least certain are lo,
  th, ta, te, bn, ka, kk, hi and sq.

- The rows for a task's service time by resource (its section title, the line that explains
  ticking a pool, and the three validation messages for a time that names a pool the model lacks,
  names one twice or names one the task does not need) were machine-drafted from the plain
  meaning of the English, with each catalog's own words for service time, pool, block and needs
  from its existing rows (the English says "resource" in the section title where the pool is
  meant, as the models' own pools are resources). Not checked against any other source and not
  reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi and sq.
- The rows for the Layout and 3D views drawn from the layout (M5.5, L3: Positions from the
  layout, Every block is placed, and the 3D view's note for a model with no layout) replace the
  two rows that said positions came from the diagram. They were machine-drafted from the plain
  meaning of the English, with each catalog's own words for Layout, Unplaced and block from its
  existing rows. Not checked against any other source and not reviewed by native speakers; the
  least certain are lo, th, ta, te, bn, ka and kk.
- The rows for decision tables (ROADMAP M5.5, L10: the decision table window, its hit policies
  and aggregations, the inspector's link, the two undo names and the four validation messages)
  were machine-drafted from the plain meaning of the English and OMG DMN's terms, with each
  catalog's own words for block, rule, output and default from its existing rows. The policy
  name Unique inside the overlap message stays in English, as DMN spells it in a file. Not
  checked against any other source and not reviewed by native speakers; the least certain are
  lo, th, ta, te, bn, ka, kk and sq ("hit policy").
- The two rows for the decision table window shown read-only (M5.5, L10: its note on where a
  table is edited, and the status bar's addition to Saved and Downloaded that a model's
  decision tables were not written) were machine-drafted from the plain meaning of the English,
  with each catalog's own words for decision table, file and command from its existing rows;
  `.dmn` and `dmn.set` stay as written. The rows for Add rule and Remove rule stay for the
  window's editing, which comes back with the app writing `.dmn` files. Not checked against any
  other source and not reviewed by native speakers; the least certain are lo, th, ta, te, bn,
  ka, kk and sq.
- The row for the validation message of a decision table too large to check in full (M5.5,
  L10: its rules may overlap, or leave inputs no rule matches) was machine-drafted from the
  plain meaning of the English, with each catalog's own words for decision table, rule, input
  and "no rule matches" from its rows for the other decision table messages. Not checked
  against any other source and not reviewed by native speakers; the least certain are lo, th,
  ta, te, bn, ka, kk and sq.
- The row for the status bar after a Save that leaves the decision tables unsaved (M5.5, L10:
  the model kept open rather than closed or replaced) was machine-drafted from the plain meaning
  of the English, reusing each catalog's own row for "Its decision tables were not written" and
  its words for model and saving. Not checked against any other source and not reviewed by
  native speakers; the least certain are lo, th, ta, te, bn, ka, kk and sq.
- The rows for the properties of the selection (M5.5, U2: a field's reset, why a value is in
  bold, mixed values across selected blocks, a flow's page with its condition and Remove flow,
  and the properties several blocks share) were machine-drafted from the plain meaning of the
  English, with each catalog's own words for reset, default, flow, condition, block and
  properties from its existing rows; "Flow" has the context `connection`, as a connection
  between blocks (the word the catalog uses in "Remove the flow {id}"). Not checked against any
  other source and not reviewed by native speakers; the least certain are lo, th, ta, te, bn,
  ka, kk and sq.
- The rows for the layout's three validation messages (M5.5, L5: a place off its conveyor's path,
  divert points out of order along a path, a junction with a negative transfer time) were
  machine-drafted from the plain meaning of the English, with each catalog's own words for
  conveyor, flow, path, block and transfer time from its existing rows. The catalogs have no word
  for a junction, so each uses a plain word for a joint or crossing point. Not checked against any
  other source and not reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka,
  kk and hi.
- The rows for drawing and editing a conveyor's path in the Layout view (M5.5, L4 part 1: Draw
  path, the points and their bends, the properties panel's path fields, the Change Path undo
  label) were machine-drafted from the plain meaning of the English, with each catalog's own word
  for the Layout view and its "drag to pan, scroll to zoom" wording from its existing rows. The
  row for a path that turns a whole circle or more in one arc reuses the second half of each
  catalog's row for a path that climbs, and the row for one that turns sharply where it starts or
  ends reuses it in turn. Not checked against any other source and not reviewed by
  native speakers; the least certain are lo, th, ta, te, bn, ka, kk and hi.
- The rows for the start page's search and its new field (Search examples, Clear search,
  Logistics and warehousing) and for the parcel sorter example's line about it, its question and
  what it teaches (which had no rows before) were machine-drafted from the plain meaning of the
  English, with each catalog's own words for conveyor, divert and parcel sorter from its existing
  rows and its "Search help and terms" wording. "Lane" is the language's plain word for a sorter
  lane or track, and "divert" a plain word for a deflecting device where the catalog had only the
  verb. Not checked against any other source and not reviewed by native speakers; the least
  certain are lo, th, ta, te, bn, ka, kk and sq.
- The rows for the repairmen-with-spares example (its title, the line about it, its question and
  what it teaches) were machine-drafted from the plain meaning of the English, with each
  catalog's own word for the machine repair crew's fitters as "repairmen" and its own words for
  machine, break down and running from the earlier example cards; a spare is the language's
  plain word for a reserve or standby machine. The authors' names and the conference's name stay
  in English and Latin script, and decimals keep the point. Not checked against any other source
  and not reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi and
  sq, and the last sentence of what it teaches (a fourth repairman against four more spares) in
  most of them.
- The rows for the job shop example (its title, the line about it, its question and what it
  teaches) were machine-drafted from the plain meaning of the English, with each catalog's own
  words for machine, worker, job, constraint and a single-server queue where it had them. The
  authors' names and the conference's name stay in English and Latin script, and the numbers and
  percentages keep the language's usual form. Not checked against any other source and not
  reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi and sq, and
  "constraint" (the bottleneck) in most of them.
- The rows for the sensor-location example (its title, the line about it, its question and what
  it teaches) were machine-drafted from the plain meaning of the English. An anchor is the
  language's word for a reference point of known position (an anchor node where that is the
  usual term), "least squares" the language's name for the method, and "the shortcut formula" a
  plain phrase for a quick direct formula. The authors' names and the proceedings' title stay in
  English and Latin script, the "and" between the names is the catalog's own, and decimals keep
  the point. Not checked against any other source and not reviewed by native speakers; the least
  certain are lo, th, ta, te, bn, ka, kk, hi and sq.
- The rows for the start page's "Science and engineering" field and for a Monte Carlo output's
  role and summary (Working steps, In the results, Working step, Root mean square, their two
  hints and the root-mean-square findings) were machine-drafted from the plain meaning of the
  English. "Root mean square" is the language's usual statistical term (quadratic mean, or the
  root of the mean square, where that is what textbooks use); a working step is a plain phrase
  for an intermediate or working calculation; the placeholders are kept as they are. Not checked
  against any other source and not reviewed by native speakers; the least certain are lo, th,
  ta, te, bn, ka, kk, hi and sq.
- The rows for a system dynamics model's stop condition (the Stop when field, its hint and
  refusal, the status line, and the sentences that say where and why a run ended early) and for
  the heat-in-a-rod example (its title, the line about it, its question and what it teaches)
  were machine-drafted from the plain meaning of the English, with each catalog's own words for
  stock, flow and run. "The method of lines" is the language's name for the numerical method
  where there is one, else a literal phrase; "blow up" and "run away" are plain phrases for a
  value growing without bound. The condition `u10 > 1000`, the placeholders, the authors' names
  and the journal's title are kept as they are, and decimals keep the point. Not
  checked against any other source and not reviewed by native speakers; the least certain are
  lo, th, ta, te, bn, ka, kk, hi and sq.
- The rows for the delayed-discharge example (its title, the line about it, its question and
  what it teaches) were machine-drafted from the plain meaning of the English, with each
  catalog's own words for patients, beds, turned away and average stay from the hospital beds
  card. "Discharge to assess" has no settled term in most languages, so it is rendered as a
  discharge with an assessment (of the care needed); a nursing home is the language's plain word
  for a care home, and care at home its word for home care. The authors' names and the workshop's
  name stay in English and Latin script. Not checked against any other source and not reviewed
  by native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi and sq, and
  "discharge to assess" in all of them.
- The rows for a model's headline result ("{label}: {value}" and "{label}: {value} ({terms})")
  keep the English punctuation, with a space before the colon in French and full-width
  punctuation in Japanese and both Chinese catalogs. Not reviewed by native speakers. The two
  rows for a headline that cannot be worked out (a result it adds up is missing from the run, or
  no run has a value for every result) were machine-drafted from the plain meaning of the
  English, with each catalog's own words for run and result; not checked against any other
  source and not reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka and kk.
  The three messages about a headline's terms (a block that does not exist, a result StochCraft
  does not report, results of different kinds) were machine-drafted the same way; "headline" is
  rendered as the language's plain words for "main result", and the block and result names are
  data, left as they are. Not reviewed by native speakers.
- The row for "Share turned away" (the share of arrivals a task with a way for those turned away
  sends down it, shown instead of "Share of arrivals lost" there) was machine-drafted from each
  catalog's own "Turned away" and its wording of the other shares ("Share balked"). Not checked
  against any other source and not reviewed by native speakers.
- The rows for where a run's random numbers came from (a file of random bytes, a seed taken from
  a source) and for comparing runs by it were machine-drafted from the plain meaning of the
  English, reusing each catalog's existing words for seed, run, random numbers and baseline; not
  checked against any other source, and not reviewed by native speakers. The least certain are
  lo, th, ta, te, bn, ka, kk, hi and sq, and "from byte {offset}" in ka, kk, hu and tr.
- The rows for choosing where a run's random numbers come from (the generator, a seed from a
  source, a file of random bytes, live from a source, with their hints and the estimate for a
  live run) and for the source manager and its keys (Sources and keys…, adding a source with its
  address, key header, JSON path and encoding, the saved-key and forget-key rows, and the note on
  keys kept in the browser) were machine-drafted from the plain meaning of the English, reusing
  each catalog's existing words for seed, run, random numbers, source, file, byte and estimate,
  and the everyday word for an API key (not the keyboard key); not checked against any other
  source, and not reviewed by native speakers. ANU, xoshiro256**, JSON and SHA-256 stay as they
  are. A public randomness beacon has no settled word in most languages, so "beacon" is a loan
  word or a plain word for a signal light. The least certain are lo, th, ta, te, bn, ka, kk, hi
  and sq, the word for beacon and for a free or paid tier everywhere, the keychain in the last
  note, ja 乱数源 and ko 소스 (they differ from the catalogs' "Source" rows, 出典 and 출처, which
  read as a citation), and the long sentence about the free tier everywhere.
- The note on what numbers from a physical source give was reworded to say that studies so far
  find no difference in accuracy against a good generator, and its rows were machine-drafted
  again the same way.
- The rows for time in system by percentile on Departures (the three percentile results and the
  share done within the target time, the inspector's checkbox, its hint, target time, working
  time and censoring note, and the two validation messages) were machine-drafted from the plain
  meaning of the English, with each catalog's own words for time in system, 95th percentile,
  "The whole clock" and its calendar messages from its existing rows; "median" is the
  language's statistical term, and "working time" its everyday word for time at work. Not
  checked against any other source and not reviewed by native speakers; the least certain are
  lo, th, ta, te, bn, ka, kk and sq.
- The row for the validation message of a uniform, truncated normal or beta whose minimum is not
  below its maximum ("set “Minimum” below “Maximum”", a beta on a range) is each catalog's own
  row for the triangular's message with its clause about the most likely value left out. Not
  checked against any other source and not reviewed by native speakers.
- The rows for the one-machine-availability example (its title, the line about it, its question
  and what it teaches) were machine-drafted from the plain meaning of the English, with each
  catalog's own words for machine, breakdown and repair from the earlier example cards;
  "availability" is the language's word for the share of time a machine can work (readiness or
  availability, not a count). The authors' names and the journal's name stay in English and Latin
  script, and decimals keep the point. Not checked against any other source and not reviewed by
  native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi and sq, and the title in
  most of them.
- The row for the finding that a machine is down part of the time while nothing waits for it
  ("{block} is down {down} of the time (available {up}); nothing waits for it.") was
  machine-drafted from the plain meaning of the English, with each catalog's own word for
  availability from the example above, and `{block}`, `{down}` and `{up}` kept. Not checked
  against any other source and not reviewed by native speakers; the least certain are lo, th, ta,
  te, bn, ka, kk, hi and sq.
- The rows for the study-room example (its title, the line about it, its question and what it
  teaches) were machine-drafted from the plain meaning of the English, with each catalog's own
  words for turned away, queue and average stay from the hospital beds card. A study room is the
  language's plain word for a quiet room to study or read in (a reading room in several
  languages), and a seat its word for a place to sit there. The authors' name and the journal's
  name stay in Latin script ("et al." is ほか, 외 and 等 in Japanese, Korean and Chinese),
  and percentages follow each catalog's spacing. Not checked against any other source and not
  reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi and sq.
- The rows for Welch's plot under the results ("Choose a warm-up": its explanation, the block's
  quantities plotted, the window's points each side, MSER-5's suggestion, the warm-up now and the
  new one) were machine-drafted from the plain meaning of the English, with each catalog's own
  words for warm-up (and its "Set a {value} warm-up"), run, number waiting and number inside.
  "Welch" is the statistician's name, transliterated where the catalog's script is not Latin
  (bg, kk, ru, sr, uk, ja, ko, zh, ta, te, hi, bn, ka) and kept in Latin script in el, lo and th;
  "MSER-5" stays as it is everywhere. Not checked against any other source and not reviewed by
  native speakers; the least certain are lo, th, ta, te, bn, ka, kk, hi and sq.

- The rows for choosing a file's scenario (the **Scenario** choice, the status bar's
  "Scenario: {name}", the question before unsaved changes are dropped, and the start page's
  count of scenarios to compare) were machine-drafted from the plain meaning of the English,
  with each catalog's own word for a scenario (as in "Changed from the inherited scenario") and
  for unsaved changes. Not checked against any other source and not reviewed by native speakers;
  the least certain are lo, th, ta, te, bn, ka and kk.

- The row for the status after a save that wrote a new file, holding only the open scenario,
  before another scenario was to open ("It was saved as a new file that holds only the open
  scenario, so the switch to {scenario} was not made.") was machine-drafted from the plain
  meaning of the English, with each catalog's own word for a scenario as in the rows above. Not
  checked against any other source and not reviewed by native speakers; the least certain are
  lo, th, ta, te, bn, ka and kk.

- The rows for how the baseline and the new run were compared (runs paired on one seed, runs
  paired on one place in a file of random numbers, independent runs on other seeds or other
  places, runs that read overlapping parts of one file and so are not judged, and paired runs of
  different lengths), with the verdict "Not judged" and the column header "Difference of means",
  were machine-drafted from the plain meaning of the English. They replace earlier rows that said
  the differences came from the change and not from chance draws, and they reuse each catalog's
  own words for seed, run, random numbers, file, interval and baseline from the rows they
  replace. Not checked against any other source and not reviewed by native speakers; the least
  certain are lo, th, ta, te, bn, ka, kk and sq.

- The rows for the Sampling setting on the model page (the choices "By inversion" and "Fast" and
  the line under them on keeping each element's random numbers in step between scenarios) were
  machine-drafted from the plain meaning of the English. They reuse each catalog's existing row
  for "Sampling" and its own words for scenario and random numbers; "By inversion" takes the
  inverse-transform method's usual name where the language has one (逆関数法, 逆变换, 역변환).
  Not checked against any other source and not reviewed by native speakers; the least certain
  are lo, th, ta, te, bn, ka and kk.

- The rows for the station-lifts example (its title, the line about it, its question and what it
  teaches) were machine-drafted from the plain meaning of the English. "Lift" is the language's
  everyday word for a passenger lift (elevator), "subway" its word for an underground railway,
  and New York takes the language's usual spelling; MTA and data.ny.gov stay in Latin script, and
  numbers are written as each catalog writes them in the one-machine-availability rows. Not
  checked against any other source and not reviewed by native speakers; the least certain are
  lo, th, ta, te, bn, ka, kk, hi and sq.
- The rows for the confidence level (Confidence level, its hint, the baseline's "Judge the rows
  together (Bonferroni)" and the note for rows judged together) were machine-drafted from the
  plain meaning of the English, using each catalog's existing words for interval, row, verdict
  and run. The rows that named 95% ("± 95% CI", "Difference (95%)", the notes under the results
  and the baseline table) keep each catalog's wording with `{level}` in place of 95; the
  settled-measures row keeps its wording with the level added in parentheses. Not checked against
  any other source and not reviewed by native speakers; the least certain are lo, th, ta, te, bn,
  ka, kk, hi and sq.
- The row for a three-point estimate's upper point at another quantile ("{q}% quantile
  {value}") was machine-drafted with each language's usual word for a quantile (from Wikipedia's
  interlanguage links for "Quantile" where there was one), and `{q}` and `{value}` kept. Not
  reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka and kk.
- The row for the observed-data field "From how many data sets (0 if not known)" was
  machine-drafted from the plain meaning of the English, with each language's everyday word for
  a data set. Not reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka
  and kk.
- The row "Mean number waiting, with its {level}% band" is each catalog's row for the 95% band
  with the number replaced by `{level}`, so it keeps that row's wording and the catalog's way of
  writing a percentage.
- The same holds for the bar charts' tooltip "{name}: {mean}{unit}\n{level}% interval …" and the
  pre-run line "Makes {n} independent run … a {level}% confidence interval." (both plural rows),
  each from its row for 95%; and "{q}% quantile" is each catalog's row for "{q}% quantile
  {value}" without the value.
- The message "The three-point estimate of {block} cannot be fitted: no Weibull distribution has
  these points. Correct the points." keeps the start and end of each catalog's row for points out
  of order; its middle clause, with each catalog's name for the Weibull distribution, was
  machine-drafted. Not reviewed by native speakers; the least certain are lo, th, ta, te, bn, ka
  and kk.

- The rows for the four power examples (repair crews after power line faults, spare poles for
  poles that fail, a street fed by one line or two, a home battery in an outage: each one's
  title, the line about it, its question and what it teaches), for the start page's "Energy and
  utilities" field and for the result "Share of time empty" were machine-drafted from the plain
  meaning of the English. A fault is the language's everyday word for a breakdown on a power
  line, a crew its word for a repair team, a pole its word for a utility pole, and an outage its
  word for a power cut; SA Power Networks, the Australian Energy Regulator and Greater Adelaide
  stay in English and Latin script, South Australia takes the language's usual name, numbers
  keep the decimal point, and 1,000 is written without a separator. Not checked against any
  other source and not reviewed by native speakers; the least certain are lo, th, ta, te, bn,
  ka, kk, hi and sq.

**Adding or changing a string:** add the English in the code through `i18n::t` (or `tf`, `tn`),
then add its row to each catalog here, or leave it out to show English until it is translated.
Right-to-left languages are not offered until the layout is mirrored.
