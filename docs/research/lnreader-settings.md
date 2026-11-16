# LNReader settings inventory and Taishan parity

**Status:** research, not an implementation plan  
**LNReader source:** `lnreader@dc394e85` (app version 2.1.4)  
**Taishan source:** `taishan@23395ad`  
**Research date:** 2026-11-16

## Summary

- LNReader's Settings hub has ten destinations: General, Appearance, Library, Reader,
  Repositories, Custom Code, Tracking, Backup, Advanced, and Genre taxonomy.
- Most preferences live in five MMKV objects; repository URLs live in SQLite. Writes are immediate.
  Settings are device-local, not account-synced; backup is the only portability path.
- Taishan has no settings hub. Its only dedicated settings card is Account & sync, with theme and
  text size. Library, source, and reader controls are scattered across their feature screens.
- Taishan is ahead on account sync, curated source discovery, per-source preferences, and plugin
  history/rollback. It is behind on reader typography, appearance, library presentation controls,
  backup/export, and the general/app-management settings that depend on features Taishan lacks.
- Largest implementation-ready gap: reader typography and chrome, already specified in
  `.scratch/reader-typography/spec.md`.

## Scope and method

This document inventories the settings surface of LNReader's Android app from its source code, then
maps it to Taishan's current controls. It covers:

- the Settings hub and every screen reachable from it;
- settings-bearing surfaces outside the hub (More quick toggles, Browse settings, the in-reader
  sheet, and per-novel settings);
- how each value is stored, defaulted, validated, and consumed.

It does not cover feature screens that merely display data. Every factual claim is tied to the file
that owns the behavior. No device or visual QA was performed; UI labels come from the English
translation table.

Status terms used in the parity matrix:

- **Ahead** — Taishan has a stronger or broader implementation.
- **Parity** — equivalent user-facing behavior.
- **Partial** — the concept exists, but the option set or behavior is materially narrower.
- **Missing** — no equivalent surface.
- **Deferred** — belongs to a Taishan roadmap area that is not implemented yet.
- **N/A** — the Android behavior does not map to Taishan's native/web architecture.

---

## 1. Information architecture

LNReader reaches Settings through **More → Settings**. The hub is a flat list of ten destinations
with no grouping, search, or conditional rows (`lnreader/src/screens/settings/SettingsScreen.tsx:18-121`).

| # | Destination | Purpose | Source |
|---|---|---|---|
| 1 | General | time tracking, inactivity, download cooldown, haptics, loading animations | `lnreader/src/screens/settings/SettingsScreen.tsx:20-28` |
| 2 | Appearance | theme mode, palette, accent, language, dates, nav layout | `lnreader/src/screens/settings/SettingsScreen.tsx:30-38` |
| 3 | Library | display, badges, sorting, categories, updates, auto-download | `lnreader/src/screens/settings/SettingsScreen.tsx:40-48` |
| 4 | Reader | display, theme, navigation, accessibility | `lnreader/src/screens/settings/SettingsScreen.tsx:50-58` |
| 5 | Repositories | add, edit, enable, delete plugin repositories | `lnreader/src/screens/settings/SettingsScreen.tsx:60-68` |
| 6 | Custom Code | text replacement/removal and CSS/JS snippets | `lnreader/src/screens/settings/SettingsScreen.tsx:70-74` |
| 7 | Tracking | AniList, MyAnimeList, MangaUpdates, Kitsu login/logout | `lnreader/src/screens/settings/SettingsScreen.tsx:76-84` |
| 8 | Backup | local, Google Drive, self-host, automatic backups | `lnreader/src/screens/settings/SettingsScreen.tsx:86-94` |
| 9 | Advanced | diagnostics, cache/data clearing, DoH, user agent | `lnreader/src/screens/settings/SettingsScreen.tsx:96-104` |
| 10 | Genre taxonomy | grouping genres for statistics | `lnreader/src/screens/settings/SettingsScreen.tsx:106-114` |

Adjacent settings surfaces:

- **More screen** has two live toggles outside Settings: *Downloaded only* and *Incognito mode*,
  stored in `LIBRARY_SETTINGS` (`lnreader/src/screens/more/MoreScreen.tsx:89-124`). Downloads,
  categories, statistics, and About are also entries there (`lnreader/src/screens/more/MoreScreen.tsx:127-161`).
- **Browse settings** is opened from the Browse screen menu, not the Settings hub
  (`lnreader/src/screens/browse/BrowseScreen.tsx:55-58`).
- **Reader bottom sheet** owns TTS and some quick reader actions that are not on the Settings →
  Reader screen (`lnreader/src/screens/reader/components/ReaderBottomSheet/TTSTab.tsx:291-410`).
- **Novel screen** owns per-novel chapter sort/filter/title settings and excluded scanlators
  (`lnreader/src/hooks/persisted/useNovelSettings.ts:39-117`).

---

## 2. Storage model

LNReader uses MMKV objects for most settings and SQLite for repositories. The settings screens write
immediately; there is no global Save/Cancel (`lnreader/src/hooks/persisted/useSettings.ts:359-460`).

| Store | Contents | Defaults / notes | Source |
|---|---|---|---|
| `APP_SETTINGS` | app-wide general, appearance, library-update, download, novel, time-tracking fields | one JSON object; missing fields rely on consumer fallbacks | `lnreader/src/hooks/persisted/useSettings.ts:17,44-108,249-300` |
| `BROWSE_SETTINGS` | tracker discover toggles and global-search concurrency | `showMyAnimeList/showAniList=true`, concurrency stored as 3 but read as 1 when absent | `lnreader/src/hooks/persisted/useSettings.ts:113-117,302-305` |
| `LIBRARY_SETTINGS` | display, badges, sort/filter, categories, incognito, downloaded-only | partial defaults merged at read time | `lnreader/src/hooks/persisted/useSettings.ts:119-135,383-410` |
| `CHAPTER_GENERAL_SETTINGS` | reader navigation, fullscreen, auto-scroll, TTS-enable | one JSON object; unique reader/navigation defaults | `lnreader/src/hooks/persisted/useSettings.ts:139-160,307-325` |
| `CHAPTER_READER_SETTINGS` | reader typography, theme colors, custom code, TTS, EPUB | one JSON object; TTS nested with explicit fallbacks | `lnreader/src/hooks/persisted/useSettings.ts:162-215,327-356,414-460` |
| `THEME_MODE`, `APP_THEME_ID`, `AMOLED_BLACK`, `CUSTOM_ACCENT_COLOR` | appearance | standalone MMKV keys rather than `APP_SETTINGS` | `lnreader/src/hooks/persisted/useTheme.ts:158-161` |
| `APP_LOCALE` | app language | empty means device/default | `lnreader/src/i18n/translations.ts:129-165` |
| `LANGUAGES_FILTER` | Browse language filter | JSON array; can be emptied | `lnreader/src/hooks/persisted/usePlugins.ts:25,33-35,149-157` |
| `TRACKERS`, `ACTIVE_TRACKER` | tracker credentials and last active service | plaintext MMKV; no encryption key | `lnreader/src/hooks/persisted/useTracker.ts:14-18,40-45` |
| `SELF_HOST_BACKUP` | self-host backup URL | plaintext | `lnreader/src/hooks/persisted/useSelfHost.ts:3-10` |
| `GENRE_TAXONOMY` | genre-group tree | in-code fallback taxonomy | `lnreader/src/hooks/persisted/useGenreTaxonomy.ts:4-12` |
| `USER_AGENT` | optional network user agent | falls back to device UA | `lnreader/src/hooks/persisted/useUserAgent.ts:5-16` |
| SQLite `Repository` | plugin repository URLs and enabled flag | no seeded repository | `lnreader/src/database/schema/repository.ts:13-15`; `lnreader/src/screens/settings/SettingsRepositoryScreen/SettingsRepositoryScreen.tsx:35-38` |

Key properties:

- **Device-local by default.** LNReader has no account system or settings sync. Tracker progress is
  one-way and per-novel; backups are the only settings portability path.
- **Immediate writes.** Every control persists on press; there is no unsaved draft.
- **Partial-object tolerance is uneven.** Whole-object defaults apply only when the key is absent;
  later-added optional fields (`dateFormat`, `relativeTimestamps`, cooldown, inactivity) rely on
  per-consumer fallbacks (`lnreader/src/hooks/persisted/useSettings.ts:90,105,359-369`).
- **Backup includes most settings.** `Setting.json` serializes all MMKV keys except a short
  exclusion list; tracker tokens are not excluded (`lnreader/src/services/backup/utils.ts:65-88`).
- **No encryption.** MMKV is created without an encryption key, and backup archives are plain ZIPs
  (`lnreader/src/utils/mmkv/mmkv.ts:3`; `lnreader/src/services/backup/local/index.ts:53-76`).

---

## 3. Screen inventory

### 3.1 General

(`lnreader/src/screens/settings/SettingsGeneralScreen/SettingsGeneralScreen.tsx:42-100`)

| Setting | Control | Options / default | Storage | Behavior |
|---|---|---|---|---|
| Enable time tracking | switch | default `true` | `timeTrackingEnabled` | gates reading-time accounting; suppressed by incognito |
| Inactivity timeout | radio dialog | Never, 1, 3, 5, 10, 15, 30 min; default 5 min | `inactivityTimeoutMs` | pauses time tracking after inactivity; `undefined` means Never |
| Chapter download cooldown | numeric dialog | seconds; default 1000 ms | `chapterDownloadCooldownMs` | sleep between sequential chapter downloads |
| Disable haptic feedback | switch | default `false` | `disableHapticFeedback` | suppresses the one long-press impact call |
| Disable loading animations | switch | default `false` | `disableLoadingAnimations` | disables skeleton shimmer animations |

Incognito is *not* in General. It is a More-screen switch stored in `LIBRARY_SETTINGS`, and it
suppresses history, progress writes, tracker updates, and time tracking
(`lnreader/src/screens/more/MoreScreen.tsx:100-124`; `lnreader/src/screens/reader/hooks/useChapter.ts:80-93,437-516`).

### 3.2 Appearance

(`lnreader/src/screens/settings/SettingsAppearanceScreen/SettingsAppearanceScreen.tsx:180-299`)

| Setting | Control | Options / default | Storage | Behavior |
|---|---|---|---|---|
| Theme mode | segmented control | System / Light / Dark; default System | `THEME_MODE` | follows system appearance with a live listener |
| Theme palette | horizontal cards | 9 paired MD3 palettes, plus Dynamic when supported | `APP_THEME_ID` | id selects the light/dark counterpart in the current mode |
| Pure black dark mode | switch, dark themes only | default `false` | `AMOLED_BLACK` | forces background/surface to `#000000` |
| Accent color | color picker | unset | `CUSTOM_ACCENT_COLOR` | overrides primary/secondary; hidden for Dynamic |
| App language | radio dialog | 35 locales + Default; default device locale | `APP_LOCALE` | restart required because locale is fixed at import |
| Date format | radio dialog | default, MM/DD/YY, DD/MM/YY, YYYY-MM-DD, DD MMM YYYY, MMM DD, YYYY | `dateFormat` | default uses `Intl.DateTimeFormat` |
| Relative timestamps | switch | default `true` | `relativeTimestamps` | dates within ±6 days use calendar labels |
| Hide backdrop | switch | default `false` | `hideBackdrop` | hides the novel-info header backdrop |
| Show library resume FAB | switch | default `false` | `useFabForContinueReading` | replaces the header read button with a continue FAB |
| Show updates in nav | switch | default `true` | `showUpdatesTab` | removes the Updates tab |
| Show history in nav | switch | default `true` | `showHistoryTab` | removes the History tab |
| Always show nav labels | switch | default `true` | `showLabelsInNav` | when off, only the focused tab shows a label |

Theme implementation notes: 9 palette pairs share ids `100..108`; selecting a palette clears the
custom accent; AMOLED is applied only when the resolved theme is dark; Dynamic is prepended when
supported (`lnreader/src/hooks/persisted/useTheme.ts:58-126,139-195`; `lnreader/src/theme/md3/index.ts:22-39`).

### 3.3 Library

(`lnreader/src/screens/settings/SettingsLibraryScreen/SettingsLibraryScreen.tsx:194-387`)

| Setting | Control | Options / default | Storage | Behavior |
|---|---|---|---|---|
| Display mode | radio dialog | Compact, Comfortable, Cover-only, List; default Comfortable | `displayMode` | library presentation |
| Items per row | radio dialog | 1–5; default 3 | `novelsPerRow` | grid density |
| Novel badges | checkbox dialog | download, unread, number of items; defaults on/on/off | `showDownloadBadges`, `showUnreadBadges`, `showNumberOfNovels` | card overlays |
| Continue reading button | switch | default `false` | `showContinueReadingButton` | show a continue button on cards |
| Novel sort | radio dialog | 7 keys × asc/desc; default date added desc | `sortOrder` | library ordering |
| Categories | row | opens Categories screen | — | category management lives outside Settings |
| Default category | radio dialog | app default, any user category, or always ask | `defaultCategoryId`, `promptForCategoryOnAdd` | applies when adding a novel |
| Update library on launch | switch | default `false` | `updateLibraryOnLaunch` | refreshes all library novels at startup |
| Show library resume FAB | switch | default `false` | `useLibraryFAB` | a different FAB from the Appearance one |
| Default chapter sort | radio dialog | position asc/desc; default asc | `defaultChapterSort` | new-novel chapter ordering |
| Automatic updates | radio dialog | Off, 12h, 24h, 48h, 72h, weekly; default Off | `automaticLibraryUpdateIntervalHours` | schedules background updates |
| Global update categories | dialog | include/exclude category ids | `globalUpdateInclude/ExcludeCategoryIds` | excludes win over includes |
| Smart update | dialog | skip completed/unstarted/with-unread; all default false | `smartUpdate*` | filters background updates |
| Refresh metadata | switch | default `false` | `refreshNovelMetadata` | refresh cover/details during updates |
| Show last update time | switch | default from `useLastUpdate` | `LAST_UPDATE_TIME` | displays update time in the library |
| Auto-download new chapters | switch | default `false` | `downloadNewChapters` | downloads new chapters after updates |

The library bottom sheet separately owns the live `filter` (`Downloaded`, `Unread`, `Started`,
`Completed`) and sort/filter state (`lnreader/src/screens/library/constants/constants.ts:8-37`;
`lnreader/src/hooks/persisted/useSettings.ts:126-128`). The Settings page does not set the default
filter.

### 3.4 Reader

(`lnreader/src/screens/settings/SettingsReaderScreen/SettingsReaderScreen.tsx:21-183`)

The screen is a live chapter preview plus a bottom sheet with four tabs: Display, Theme, Navigation,
Accessibility. It is not the only reader settings surface; TTS is only in the in-reader sheet.

**Display** (`lnreader/src/screens/settings/SettingsReaderScreen/tabs/DisplayTab.tsx:30-60`; defaults `lnreader/src/hooks/persisted/useSettings.ts:327-356`):

| Setting | Control | Range / options | Default |
|---|---|---|---|
| Text size | slider | 12–50 px, step 1 | 16 px |
| Line height | slider | 1.3–2.0×, step 0.1 | 1.5× |
| Padding | slider | 0–50 px, step 2 | 16 px |
| Text alignment | segmented | left, center, justify, right | left |
| Font style | picker | Original, Lora, Nunito, Noto Sans, Open Sans, Arbutus Slab, Domine, Lato, PT Serif, OpenDyslexic | Original |

**Theme** (`lnreader/src/screens/settings/SettingsReaderScreen/tabs/ThemeTab.tsx:38-116`):

- Five presets: white/lavender, sepia, sage, dark, black (`lnreader/src/utils/constants/readerConstants.ts:3-9`).
- Custom background and text color pickers; default `#292832` / `#CCCCCC`.
- Save/delete custom theme; presets cannot be deleted.

**Navigation** (`lnreader/src/screens/settings/SettingsReaderScreen/tabs/NavigationTab.tsx:15-218`):

| Setting | Default | Behavior |
|---|---|---|
| Volume-button scrolling | off | volume keys scroll; optional offset as a fraction of screen height |
| Vertical seekbar | on | side slider for chapter position |
| Swipe between chapters | off | horizontal chapter navigation |
| Tap to scroll | off | tap top/bottom to move through chapter |
| Paged reading | off | splits chapter into pages instead of scrolling |
| Invert volume buttons | off | only when paged reading is on |
| Disable page transitions | off | only when paged reading is on |
| Auto-scroll | off | steady automatic scroll; interval default 10 s; offset default one screen height |

**Accessibility** (`lnreader/src/screens/settings/SettingsReaderScreen/tabs/AccessibilityTab.tsx:18-92`):

| Setting | Default | Behavior |
|---|---|---|
| Fullscreen | on | hide status/navigation bars |
| Reading progress | on | percentage at the bottom |
| Battery & time | off | overlay battery/clock |
| Keep screen on | on | prevent screen sleep |
| Bionic reading | off | bold word prefixes |

Reader settings are separate from the reader bottom sheet's quick controls and from TTS. TTS
defaults live in `CHAPTER_READER_SETTINGS.tts`: enabled `true`, rate/pitch `1`, auto-page-advance
`false`, scroll-to-top `true` (`lnreader/src/hooks/persisted/useSettings.ts:340-346`; `lnreader/src/screens/reader/components/ReaderBottomSheet/TTSTab.tsx:291-410`).

### 3.5 Repositories

(`lnreader/src/screens/settings/SettingsRepositoryScreen/SettingsRepositoryScreen.tsx:35-136`)

| Element | Behavior |
|---|---|
| Repository list | reactive SQLite query; no ordering; empty state when none |
| Add | FAB opens URL dialog; no default repository is seeded |
| URL validation | regex requires `http(s)://...plugins.min.json`; unanchored substring check |
| Duplicate check | exact URL equality; unique DB index; case-sensitive |
| Edit | pressing the repository name opens the URL dialog prefilled |
| Enable / disable | switch; disable asks for confirmation; installed plugins stay installed |
| Open / copy | opens the JSON URL externally or copies it |
| Delete | confirmation; deletes the repository row only; installed plugins remain |
| Deep link | a `url` route param is auto-added through the same validation path |

Enabled repositories are merged by ascending id, and duplicate plugin ids are resolved so the
highest-id repository wins (`lnreader/src/plugins/pluginManager.ts:178-195`).

### 3.6 Custom Code

(`lnreader/src/screens/settings/SettingsCustomCodeScreen/index.tsx:125-215`)

| Area | Controls / behavior |
|---|---|
| Text rules | Replace and Remove lists; match field, optional replacement, regex or literal |
| Rule order | all removals run first, then all replacements |
| Code snippets | CSS and JS snippet lists; each has name, code, active switch, edit, delete |
| Snippet execution | active CSS is injected into the chapter WebView; active JS runs on `DOMContentLoaded` with access to chapter HTML |
| Validation | JS syntax analysis is advisory; saving is not blocked; CSS is not validated |
| Import/export | CSS/JS file import into the editor; no snippet export |
| Persistence | `removeText`, `replaceText`, `codeSnippetsCSS`, `codeSnippetsJS` inside reader settings |
| Legacy migration | old `customCSS`/`customJS` becomes active `Legacy CSS`/`Legacy JS` snippets |

This is arbitrary user JavaScript inside a WebView. It is not a declarative formatting feature and
does not map directly to Taishan's native text renderer.

### 3.7 Tracking

(`lnreader/src/screens/settings/SettingsTrackerScreen.tsx:160-338`)

| Service | Login | Stored credential | Notes |
|---|---|---|---|
| AniList | OAuth implicit flow in browser | access token, expiry, user id/score format | no refresh token |
| MyAnimeList | OAuth authorization-code flow | access + refresh tokens, expiry | revalidate row appears when expired |
| MangaUpdates | username/password dialog | session token, 365-day expiry | password is not stored |
| Kitsu | email/password dialog | access + refresh tokens, expiry, user id | revalidate failure logs the user out |

Tracking is one-way. Logging in stores credentials; logging out removes them. There is no per-tracker
enable switch. A separate novel-screen track sheet opts individual novels in
(`lnreader/src/screens/novel/components/Tracker/TrackSheet.tsx:26-35`).

Security-relevant implementation details:

- Tracker credentials live in unencrypted MMKV (`lnreader/src/hooks/persisted/useTracker.ts:40-45`).
- Backups include tracker tokens when Settings is selected (`lnreader/src/services/backup/utils.ts:65-88`).
- Self-host backup accepts plain `http://` and sends no authentication header
  (`lnreader/src/api/remote/index.ts:5-35`).
- Kitsu client credentials are hardcoded in the bundle (`lnreader/src/services/Trackers/kitsu.ts:22-25`).
- MyAnimeList's stored expiry omits a seconds-to-milliseconds conversion, so its revalidate row is
  effectively always visible (`lnreader/src/services/Trackers/myAnimeList.ts:71-75`).

### 3.8 Backup

(`lnreader/src/screens/settings/SettingsBackupScreen/index.tsx:141-198`)

| Area | Options / behavior |
|---|---|
| Remote: Self Host | free-text host; `GET` must return JSON `{name:"LNReader"}` within 2 s; create/restore/list |
| Remote: Google Drive | OAuth with `drive.file` scope; `LNReader` folder; sign in/out; create/restore |
| Local: Create | ZIP named `lnreader_backup_YYYY-MM-DD_HH_mm.zip` via Android document picker |
| Local: Restore | pick a ZIP; restore manifest-selected sections |
| Automatic frequency | Off, 6h, 12h, 24h, 48h, weekly; default Off |
| Automatic location | chosen directory; default app external `Backups` directory |
| Backup contents | Library data, Settings, Plugins, Downloaded chapters (all true by default) |

The archive is a plain ZIP. `Setting.json` includes app/reader/update preferences; `NovelAndChapters/`
and `Covers/` carry library data; `Plugins.json` and `plugins.zip` carry plugins; `novel-files.zip`
carries downloaded content (`lnreader/src/services/backup/utils.ts:105-205`; `lnreader/src/services/backup/fileSections.ts:12-31`).
Automatic backups run with all four sections enabled and do not show the contents dialog
(`lnreader/src/services/backup/options.ts:8-31`; `lnreader/src/services/backgroundTasks/automaticBackupSchedule.ts:5-26`).

### 3.9 Advanced

(`lnreader/src/screens/settings/SettingsAdvancedScreen.tsx:101-161`)

| Section | Control | Behavior |
|---|---|---|
| Diagnostics | Share crash logs | builds a diagnostic report and opens the Android share sheet |
| Data Management | Clear cached novels | deletes non-library novel rows, caches, and files |
| Data Management | Clear updates tab | nulls app-wide chapter/novel update timestamps |
| Data Management | Delete read chapters | deletes downloaded files for read+downloaded chapters; read flags remain |
| Networking | Clear cookies | clears WebView cookies **and** the entire plugin KV store, no confirmation |
| Networking | DNS over HTTPS | Android-only optional module; 12 resolvers + Disabled; restart required |
| Networking | User Agent | editable string; Reset restores the device UA |

There is no request-timeout, log-level, or HTTP-cache control in Advanced
(`lnreader/src/screens/settings/SettingsAdvancedScreen.tsx:101-163`).

### 3.10 Genre taxonomy

(`lnreader/src/screens/settings/SettingsTaxonomyScreen/SettingsTaxonomyScreen.tsx:160-403`)

| Element | Behavior |
|---|---|
| Genre groups | parent group with child genres; default fallback Fantasy/Lead/Romance |
| New group | name required; duplicate normalized names refused |
| Add child | per-group duplicate check; suggestions from library genres |
| Delete child | immediate, no confirmation |
| Delete group | confirmation; deletes group and child mappings |
| Scope | statistics presentation only; does not rewrite source genres |

### 3.11 Settings outside the hub

| Surface | Settings | Storage |
|---|---|---|
| More | Downloaded only, Incognito mode | `LIBRARY_SETTINGS.downloadedOnlyMode/incognitoMode` (`lnreader/src/screens/more/MoreScreen.tsx:23-32,89-124`) |
| Browse settings | global search concurrency (1–10), show AniList/MyAnimeList, language switches | `BROWSE_SETTINGS`, `LANGUAGES_FILTER` (`lnreader/src/screens/browse/settings/BrowseSettings.tsx:51-92`) |
| Reader sheet | TTS enable, engine/voice, speed/pitch, auto page advance, scroll to top | `CHAPTER_GENERAL_SETTINGS.TTSEnable`, `CHAPTER_READER_SETTINGS.tts` (`lnreader/src/screens/reader/components/ReaderBottomSheet/TTSTab.tsx:291-410`) |
| Novel screen | chapter sort, chapter filters, show chapter titles, excluded scanlators | per-novel MMKV prefix (`lnreader/src/hooks/persisted/useNovelSettings.ts:39-117`; `lnreader/src/hooks/persisted/useNovel/types.ts:3-24`) |

---

## 4. Taishan baseline

Taishan stores everything in one local `profile.json`; the sync Worker carries progress and shelf
membership, not settings (`taishan/src/store.rs:128-155`; `taishan/src/net.rs:95-112`).

| Setting / control | Where | Storage | Default / range | Notes |
|---|---|---|---|---|
| Light/dark theme | Account & sync; reader toolbar | `profile.dark`, `profile.theme_set` | first run dark; toggle persists | startup re-forces dark until `theme_set`; no System mode, no accent/palette |
| Text size | Account & sync; reader toolbar | `profile.font_scale` | 1.0; toolbar 0.85–1.45 step .05 | profile validation resets only outside 0.5–2.5 |
| Reader typeface/leading/measure/alignment | — | — | fixed Inter-like body, 17 pt body/29 pt leading, 19 pt first paragraph, 700 pt max measure, start-aligned | no controls |
| Reader fullscreen/focus | — | — | — | chrome auto-hides on scroll, but no focus mode/full-screen action |
| Library grid/list | Library toolbar | `profile.library_view` | Grid | persisted |
| Library sort | Library toolbar | `profile.library_sort` | Added | Added / Title / Unread |
| Library filter | Library toolbar | `profile.library_filter` | All | All / Unread / Reading / Finished |
| Continue reading | Library | derived | — | rail present |
| Per-source sort/filter/latest | Source browse | `profile.source_prefs[plugin_id]` | Source order / All / false | persisted per plugin |
| Repositories | Discover | `profile.repositories` | empty | add/remove only; no enable/edit |
| Source links and curated index | Discover | profile/repository state | curated index fetched on demand | curated install path |
| Source updates/rollback/history | Discover | installed plugin metadata | — | update, previous version, history |
| Account/sync | Account & sync | profile username/token/server/device | local-only until sign-in | stronger than LNReader |
| Backup/export | — | — | — | absent |
| Categories, downloads, tracking, custom code, TTS, DoH, diagnostics | — | — | — | absent |

Relevant source: `taishan/src/screens/account.rs:83-167`; `taishan/src/screens/source_reader.rs:12-222`;
`taishan/src/ui/theme.rs:62-67`; `taishan/src/lib.rs:1712-1716`; `taishan/src/screens/library.rs:100-169`;
`taishan/src/screens/source_browse.rs:61-105`; `taishan/src/store.rs:75-84,128-155`;
`taishan/src/screens/discover.rs:402-552`.

Existing coverage: library view/sort/filter persistence, source preferences, profile defaults, and
reader controls are exercised in `taishan/src/tests.rs:1589-1612,2639-2830`. The Account screen is
not driven by any test, so the theme switch, `theme_set`, text-size stepping, and the UI clamp have
no regression coverage.

---

## 5. Parity matrix

| Area | Capability | LNReader | Taishan | Status |
|---|---|---|---|---|
| Hub | One settings destination | 10 screens | none; Account only | Missing |
| Account | Sign-in / cross-device sync | none | account, device, last-write-wins shelf/progress | Ahead |
| Appearance | Light/dark/system theme | System/Light/Dark | dark/light only | Partial |
| Appearance | Theme palettes, accent, AMOLED | 9 palettes + dynamic + accent + pure black | none | Missing |
| Appearance | Language, date format, relative timestamps | 35 locales; 6 formats; relative | none | Missing |
| Appearance | Nav tabs/labels, backdrop, FAB | toggles | 3-item nav; no backdrop/FAB | N/A / Partial |
| General | Time tracking and inactivity | on by default; 5 min | none (stats later) | Missing / Deferred |
| General | Haptics, loading animation | toggles | N/A | N/A |
| General | Download cooldown | 1 s default | no downloads | Deferred |
| Library | Grid/list and continue reading | 4 display modes + button/FAB | grid/list + rail | Partial |
| Library | Density, badges, cover-only | 1–5 per row; 3 badges | no density/badge controls | Partial |
| Library | Sort/filter | 7 sort keys × asc/desc; 4 filters + downloaded-only | 3 sort keys; 4 filters | Partial |
| Library | Categories/default category | full category system | no categories | Missing / Deferred |
| Library | Auto-update, smart filters, metadata refresh | interval, categories, smart filters | none | Missing / Deferred |
| Library | Auto-download new chapters | switch | no downloads | Deferred |
| Reader | Text size and light/dark | 12–50 px + theme presets | percentage + dark/light | Partial |
| Reader | Typeface, leading, padding, alignment | 10 fonts, 1.3–2× leading, 0–50 px padding, 4 alignments | fixed | Missing |
| Reader | Reader theme presets/custom colors | 5 presets + custom bg/text + saved themes | fixed theme colors | Missing |
| Reader | Fullscreen/focus | fullscreen + progress/battery/keep-on | auto-hiding chrome only | Partial |
| Reader | Page mode, swipe, tap, volume, seekbar, auto-scroll | all | scroll + chapter buttons | Partial |
| Reader | TTS | engine/voice/rate/pitch/auto-advance | none | Missing / Deferred |
| Reader | Custom text rules / CSS / JS | user JS/CSS in WebView | native renderer | N/A |
| Sources | Repository add/edit/enable/delete | full management | add/remove; updates/rollback | Partial |
| Sources | Curated discovery | repositories only | curated index + one-link install | Ahead |
| Sources | Per-source sort/filter/latest | language/global search only | persisted per plugin | Ahead |
| Sources | Update history/rollback | update detection | visible history + rollback | Ahead |
| Tracking | AniList/MAL/MangaUpdates/Kitsu | 4 services, one-way | none (Later) | Missing / Deferred |
| Backup | Local/Drive/self-host/automatic | full + selectable contents | none (Later) | Missing / Deferred |
| Advanced | Clear caches/read chapters/updates | manual controls | automatic cover pruning only | Partial |
| Advanced | DoH / user agent / diagnostics | Android DoH, UA, crash logs | per-source headers only | Missing / N/A |
| Taxonomy | Genre groups/normalization | stats-only taxonomy | none | N/A / Deferred |

---

## 6. Implementation implications

The matrix separates settings that are **missing UI over an existing model** from settings that
require a new subsystem.

### Highest-value, lowest-new-model work

1. **Reader typography and chrome.** The existing `.scratch/reader-typography/spec.md` already
   specifies typeface, leading, measure, alignment, focus mode, and persistence. This is the
   largest daily-reading gap and maps cleanly to Taishan's renderer.
2. **A real Settings surface and Appearance screen.** Start with System/Light/Dark, date format,
   relative timestamps, and a reset path. A theme palette/accent system is optional and can follow.
3. **Library presentation controls.** Add density, badge toggles, and a broader sort set before
   categories or background updates. These reuse existing profile fields and library state.
4. **Local backup/export/import.** Taishan's single profile JSON makes a local archive simpler than
   LNReader's multi-store backup. Do this before cloud/self-host backup. Settings are device-local,
   so this is the only portability path.

### Requires a new subsystem

- Categories and genre taxonomy (needs library categories and statistics).
- Downloads, download queue, cooldown, auto-download.
- Tracking services and per-novel tracker links.
- TTS engines/voices.
- DoH and Android-only diagnostics.

### Deliberate non-parity

- **Custom CSS/JS:** LNReader executes arbitrary user JavaScript inside a chapter WebView. Taishan
  renders text natively; copying this would add a scripting runtime, not a setting. Only declarative
  text replacement/removal is a plausible subset.
- **Android navigation controls:** volume buttons, haptics, status-bar battery/time, and keep-screen-on
  do not map to desktop/web. Keyboard/trackpad gestures would need a separate design.
- **Incognito:** LNReader's incognito suppresses history, progress, and tracker writes. Taishan could
  add a local "don't record progress" mode, but it should be its own privacy feature, not a copied
  toggle.

### Pitfalls in LNReader worth not copying

- `BROWSE_SETTINGS.globalSearchConcurrency` is stored as 3 but every read path falls back to 1.
- MyAnimeList expiry omits the seconds→milliseconds conversion, so revalidation is effectively
  always offered.
- MangaUpdates has a revalidate implementation but no UI row.
- The language filter can be emptied, after which no plugins match.
- Clear cookies wipes the entire plugin key-value store without confirmation.
- "Delete read chapters" only deletes downloaded files; the label overstates it.
- Tracker tokens are plaintext in MMKV and are included in unencrypted backups.
- Self-host backup accepts plain HTTP and sends no authentication.

---

## 7. Open product decisions

1. **Should Taishan sync settings across devices?** LNReader does not. Taishan's sync payload
   currently excludes settings. Local-only is the parity choice; synced settings would be a new
   contract and a conflict-resolution problem.
2. **Should backup be local-only or include cloud/self-host?** A local archive is enough for
   portability and avoids credential handling. Cloud backup is a separate trust decision.
3. **Is a declarative text-rule feature wanted?** It can reuse the chapter text pipeline without
   executing user JavaScript, but it adds persistent transformation state to the reader.
4. **Which appearance features matter on a desktop/web reader?** System theme, measure, typeface,
   and date formatting are high value. Accent palettes and nav-label toggles are lower value.

---

## 8. Source index

Primary code:

- `lnreader/src/screens/settings/SettingsScreen.tsx`
- `lnreader/src/screens/settings/SettingsGeneralScreen/`
- `lnreader/src/screens/settings/SettingsAppearanceScreen/`
- `lnreader/src/screens/settings/SettingsLibraryScreen/`
- `lnreader/src/screens/settings/SettingsReaderScreen/`
- `lnreader/src/screens/settings/SettingsRepositoryScreen/`
- `lnreader/src/screens/settings/SettingsCustomCodeScreen/`
- `lnreader/src/screens/settings/SettingsTrackerScreen.tsx`
- `lnreader/src/screens/settings/SettingsBackupScreen/`
- `lnreader/src/screens/settings/SettingsAdvancedScreen.tsx`
- `lnreader/src/screens/settings/SettingsTaxonomyScreen/`
- `lnreader/src/hooks/persisted/useSettings.ts`
- `lnreader/src/hooks/persisted/useTheme.ts`
- `lnreader/src/hooks/persisted/useNovelSettings.ts`
- `lnreader/src/screens/more/MoreScreen.tsx`
- `lnreader/src/screens/browse/settings/BrowseSettings.tsx`

Taishan comparison:

- `taishan/src/store.rs`
- `taishan/src/screens/account.rs`
- `taishan/src/screens/source_reader.rs`
- `taishan/src/screens/library.rs`
- `taishan/src/screens/source_browse.rs`
- `taishan/src/screens/discover.rs`
- `taishan/src/lib.rs`
- `taishan/src/tests.rs`
- `taishan/.scratch/reader-typography/spec.md`
