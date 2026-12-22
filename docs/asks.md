# Asks ledger

Updated each round by the merge coordinator.

Every feature or change Aidan asked for since 2026-12-15, newest first. Status: `#N` merged, `#N` open, **open** (no PR yet), or *won't do*.

## 2026-12-22

| Date | Ask | Status |
| --- | --- | --- |
| 12-22 | "everything in library settings tab still not working just shows loading state" | `#150` merged |
| 12-22 | External fetch left no files: say why, and show the exit code and last stderr line instead of the generic error | `#142` merged |
| 12-22 | Cut v0.3.0 | `#143` merged, tagged v0.3.0 |

## 2026-12-21

| Date | Ask | Status |
| --- | --- | --- |
| 12-21 | "have u added full custom downloader support ?", "merge custom downloader support a soon as u can" | `#127` merged |
| 12-21 | Downloader as fallback when a hunt finds nothing (Deezer album to Spotify link via UPC) | `#142` merged |
| 12-21 | "make downloader name appear as the filename not the path name" in "Fetch with…" | `#142` merged |
| 12-21 | "pls fix that critical error tho", "put it in next patch" (callback parse) | `#142` merged |
| 12-21 | "set up everything we need for helmarr and homelab", "give me all commands to run step by step" | **open** |
| 12-21 | "delune id doesnt work from control centre" | `#131` merged |
| 12-21 | "searches still not indexing our files", "why no or few uploads" | `#132`, `#140` merged |
| 12-21 | Albums from Settings and Library tabs don't load; + button doesn't follow artists | `#133` merged |
| 12-21 | "still many testflight bugs still not addressed" | `#136`, `#137` merged |
| 12-21 | TestFlight feed for every app on the team, new apps picked up, with who sent each item; only auto-fix his own feedback, otherwise ask first | `#135` `#146` merged (`#82` closed) |

## 2026-12-20

| Date | Ask | Status |
| --- | --- | --- |
| 12-20 | "do 6 UI rounds each focusing on a different pillar of Ui and another 2 after for general checks", TestFlight after each | Hierarchy `#115` `#116` `#117`, type `#121` `#126` `#128` `#130`, colour `#134` `#138` `#139` `#141`, spacing `#151` `#154` `#155` merged; feedback `#156` `#157` merged, more in progress; navigation and 2 general rounds **open** |
| 12-20 | "make sure UX is good… research what top apps use… dont reinvent the wheel" | Part of the pillar rounds above |
| 12-20 | Opus only, at most 3 agents, compact between rounds, saved in CLAUDE.md | `#119` merged |
| 12-20 | "find a way to compact… make new sessions with handoffs" | `#120` merged |

## 2026-12-19

| Date | Ask | Status |
| --- | --- | --- |
| 12-19 | "make sure no features or changes are getting lost" | This file |
| 12-19 | "fibish all of it and there was more": identify and widgets, round 3 iPhone, cut waits | `#67`, `#74`, `#76` merged |
| 12-19 | Release tag after v0.2.0 | `#143` merged, tagged v0.3.0 |
| 12-19 | Open in Nautiline under ⋯ on saved playlists ("make sure opening it in nautiline works aswell") | `#144` merged |
| 12-19 | Start the UI rounds loop, grade from code, "do way more screens" | `#84`–`#88`, `#100`, `#102`–`#104`, `#109`, `#111`, `#112` merged |
| 12-19 | "i feel like explore it quite lacking… sub categories should continuously index" | `#91` merged |
| 12-19 | "imports should also happen in bg… downloads should just start in bg with animation and stop if failed and give user why" | `#81`, `#89`, `#90`, `#92`, `#105`, `#114` merged |
| 12-19 | "diary doesnt get my previously rated albums from navidrome - all ratings must be 2 way sync preferring navidrome" | `#93` merged |
| 12-19 | Hot-reloadable settings, "especially the soulseek ones like a switch for uploading and chaging upload slots", for "a BUNCHH of settings" | `#97`, `#101` merged |
| 12-19 | "want soulseek back as a tab" | `#99` merged |
| 12-19 | Adding zip files and FLACs in Downloads like the web, "needs to be an add button" | `#69`, `#81` merged |
| 12-19 | "reorganise settings well to be like nautiline" | `#101` merged |
| 12-19 | Split albums: "please stop it ever happening again", "make it so the app can identify and fix this"; leave Navidrome grouping as is | `#108` merged |
| 12-19 | "tags and covers and duplicates dont load or refresh" | `#108`, `#111` merged |
| 12-19 | Playback handoff | *won't do* (he chose "Drop it") |
| 12-19 | Last.fm scrobbling | `#107`, `#113` merged |
| 12-19 | Out now from MusicBrainz and Deezer | `#110` merged |

## 2026-12-18

| Date | Ask | Status |
| --- | --- | --- |
| 12-18 | "make it fast aswell pls no stupid wait times", for the app and the UI loops | `#76`, `#78`, `#94` merged |
| 12-18 | "pls make switch on auto pull so when we push it auto updates" | Done in the deploy repo |
| 12-18 | Spindle page returns 404 | Done in the deploy repo |
| 12-18 | UI runs graded against pro apps (Helmarr, Nautiline), verbosity checks, "make a visible changelog" | `#75`, `#80` merged, `docs/ui-rounds/` |
| 12-18 | "check all testflight feedback pls" | `#135` merged |

## 2026-12-17

| Date | Ask | Status |
| --- | --- | --- |
| 12-17 | Settings run with roles and per-member admin, invites, password resets, daily limits | `#49`, `#50`, `#58`, `#60`, `#64` merged |
| 12-17 | Explore tab from Navidrome plays, Get best copy per card; tabs Explore, Downloads ("Ready to check"), Profile, Search | `#53`, `#56`, `#59`, `#62`, `#65` merged |
| 12-17 | Identify songs "as good as shazam", a Control Center button, widgets | `#67` merged |
| 12-17 | Round 4 picks: new-release push with Get, upgrade hunter, concerts | `#73`, `#123` merged |
| 12-17 | Round 4 picks: duplicates, tag and cover fixer, storage, Soulseek ratio | `#70`, `#106` merged |
| 12-17 | "add an album diary with ratings that tie back into songs on navidrome", notifications not verbose | `#72` merged |
| 12-17 | Rating sync "2 way sync none destructive" | `#79`, `#93` merged |
| 12-17 | "the x button on searxh does nothing it should clear the search" | `#68` merged |
| 12-17 | "dont give notifications if auto inports or auto accepts… keep the notification cap" | `#58` merged |
| 12-17 | Covers show a check mark and overlay if in library, downloading if downloading | `#52`, `#63` merged |
| 12-17 | Soulseek results show library marks; confirm before downloading an album already owned | `#63` merged |
| 12-17 | "my hosting is cooked and uploads say pending" | `#51` merged |
| 12-17 | "improve flac hit rates… auto correct user typos" | `#54`, `#55` merged |
| 12-17 | "add free legal sources… must ask user first always" | `#57` merged |
| 12-17 | "redo all these buttons… so many buttons" | `#66` merged |
| 12-17 | Playlists: "a nicer view of what is missing that I can save and refer to" | `#71`, `#83` merged |
| 12-17 | "cant add flacs or downloads to automatically index and add to library from mobile app" | `#69` merged |
| 12-17 | SeekSonic and Navidrome plugins | Done in the deploy repo |
| 12-17 | Tag v0.2.0 | `#61` merged |

## 2026-12-16

| Date | Ask | Status |
| --- | --- | --- |
| 12-16 | Quality pass: bad error states, notification centre, states not refreshing, appearance, black screen after delete | `#42`–`#48` merged |
| 12-16 | "can u deploy without me preferably from workflows" | Done in the deploy repo |
| 12-16 | Release v0.1.0 and the merges | `#35`, `#38` merged |

## 2026-12-15

| Date | Ask | Status |
| --- | --- | --- |
| 12-15 | Deezer vs Soulseek look, playlist link to full albums, best-quality source with retry | `#29` merged |
| 12-15 | "make the entire thing into a sideloadeable ipa… easy for people to setup… set and forget", haptics, deep-linked push on important actions | `#27`, `#28` merged |
| 12-15 | "do all server changes pls" (watchdogs, doctor, backups, push relay, weekly digest) | `#27` merged |
| 12-15 | Docs for hunts, fix the Dependabot alerts | `#29`, `#32` merged |
| 12-15 | "make testflight build ultra fast" | `#36` merged |
| 12-15 | "the UI for mobile is reallly bad… like the web version of mobile but with liquid glass" | `#41` merged |
| 12-15 | Pasted playlist: skip albums already in the library and report back | `#37` merged |
| 12-15 | "if song is part of album and single must favour album variant" | `#37`, `#40` merged |
| 12-15 | Make the playlist on Navidrome too, ask each time, auto-approve setting off by default | `#39` merged |
| 12-15 | "should only really be flac… if not should tell me no flac", option to get others | `#40` merged |
| 12-15 | "only downloaded the songs in the playlist and not the whole album" | `#40` merged |
| 12-15 | "less verbose pls - across whole app… make UI speak for itself" | `#45`, `#75` merged |
| 12-15 | "retries all tracks - make sure doesn't pile up cache or temp data… flag albums that dont all have same quality profile" | `#152` merged |
| 12-15 | "indexing should show highest quality FULL albums first and thats how it should be sorted when searching" | `#147` `#153` merged |
