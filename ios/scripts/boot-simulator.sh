#!/usr/bin/env bash
# Boots a simulator for CI and stops the parts of iOS the app never uses: boot-simulator.sh <udid>
#
# A new simulator starts about 170 services (widgets, wallpapers, Health, Siri, News, Photos analysis,
# asset downloads...) which keep a three-core Mac at a load of 300 or more for over ten minutes, and
# everything else in the job crawls. `launchctl bootout` takes them out until the next boot. (`simctl boot
# --disabledJob` and a disabled.plist have no effect.)
set -uo pipefail
sim="$1"

unused="
  accessibility.axassetsd activityawardsd activitysharingd addressbooksyncd amsaccountsd amsengagementd
  ap.adprivacyd ap.promotedcontentd appconduitd appleaccountd appstored apsd askpermissiond assetsd
  assetsubscriptiond assistant_cdmd assistant_service assistantd avatarsd biomed biomesyncd businessservicesd
  calaccessd carkitd cdpd chronod ClipServices.clipserviced cloudd cloudphotod communicationtrustd companionappd
  contacts.postersyncd contactsd corespeechd dataaccess.dataaccessd diagnosticextensionsd duetexpertd email.maild
  eventkitsyncd familycircled financed findmy.findmylocated finhealthd fitcore fitnesscoachingd
  fitnessintelligenced followupd gamed generativeexperiencesd geoanalyticsd geod healthappd healthd homed
  homeeventsd icloudmailagent identityservicesd ids_simd intelligenceplatformd itunescloudd itunesstored
  jetpackassetd MapKit.SnapshotService Maps.mapssyncd mediaanalysisd medialibraryd mlhostd mobileassetd
  modelcatalogd modelmanagerd nanoprefsyncd.2 nanoregistryd nanoregistrylaunchd nanotimekitcompaniond navd newsd
  NPKCompanionAgent pairedsyncd parsec-fbf parsecd passd peopled photoanalysisd PosterBoard rapportd remindd
  remotemanagementd replicatord revisiond routined SafariBookmarksSyncAgent ScreenTimeAgent searchd sharingd
  siri.context.service siriactionsd siriinferenced siriknowledged sirittsd sleepd sociallayerd
  spotlightknowledged.updater StatusKitAgent suggestd swcd syncdefaultsd textunderstandingd translationd triald
  tvremoted UsageTrackingAgent voicebankingd wcd weatherd WebBookmarks.webbookmarksd
"

xcrun simctl boot "$sim" || true
date "+%T boot returned"
# shellcheck disable=SC2086
printf '%s\n' $unused | xargs -P 6 -I{} xcrun simctl spawn "$sim" launchctl bootout user/foreground/com.apple.{} 2>&1 |
  sort | uniq -c | sort -rn | awk 'NR<4'
date "+%T unused services out"
xcrun simctl bootstatus "$sim" -b >/dev/null
date "+%T booted"
