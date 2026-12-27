/**
 * Pairs main's matcher owned that this one doesn't, by the oracle's reason
 * (fixtures/matching/oracle.json), each reviewed as main's mistake. The matching tests allow
 * nothing else main owned to go missing.
 */
export const MAINS_MISTAKES: Record<string, string> = {
  "longer-title": '"Night" owned "Nightmare" and "Rain" owned "Harbor Rain": a longer title is another song.',
  "shorter-title": '"Nightmare" owned "Night".',
  "part-number": '"Tide" owned "Tide Pt. 2".',
  "version-word-main-missed": '"(Reprise)" and "(Interlude)" are other recordings; main knew only some version words.',
  "other-recording": '"Glass Hours" owned "Glass Hours (MTV Unplugged)" and "(Sped Up)": other recordings.',
  "recording-word-title": '"Glass Hours (Live)" owned a song named "Live".',
  "other-song": "A title inside another song's name with a tag.",
  "unknown-bracket": '"(Reimagined)", "(Medley)" and made-up words in brackets are other recordings: only known tags drop out.',
  "version-tag": '"(Live 1977)", "(with Orchestra)" and "(Original Version)" are other recordings.',
  "take-or-skit": '"(Alternate Take)", "(Rehearsal)" and "(Skit)" are other recordings.',
  "title-tail": '"07 Glass Hours - Part 2" and "01 Love - Song": a tail after the title is part of it.',
  "note-hides-version": '"(Mono Remix)", "(Live - Remastered 2011)" and "(Intro)" are other recordings, a note word beside them or not.',
}
