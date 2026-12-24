#!/usr/bin/env bash
# Boots a simulator for CI and stops the parts of iOS the app never uses: boot-simulator.sh <udid>
#
# A new simulator starts about 170 services (widgets, wallpapers, Health, Siri, News, Photos analysis,
# asset downloads...) which keep a three-core Mac at a load of 300 or more for over ten minutes, and
# everything else in the job crawls. `launchctl bootout` takes them out until the next boot. (`simctl boot
# --disabledJob` and a disabled.plist have no effect.) One `simctl spawn` each takes minutes in that crowd, so
# a small program inside the simulator does them all, in the first seconds, before most have started.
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
  managedappdistributiond FamilyControlsAgent homeenergyd modelcatalogd modelmanagerd nanoprefsyncd.2 nanoregistryd nanoregistrylaunchd nanotimekitcompaniond navd newsd
  NPKCompanionAgent pairedsyncd parsec-fbf parsecd passd peopled photoanalysisd PosterBoard rapportd remindd
  remotemanagementd replicatord revisiond routined SafariBookmarksSyncAgent ScreenTimeAgent searchd sharingd
  siri.context.service siriactionsd siriinferenced siriknowledged sirittsd sleepd sociallayerd
  spotlightknowledged.updater StatusKitAgent suggestd swcd syncdefaultsd textunderstandingd translationd triald
  tvremoted UsageTrackingAgent voicebankingd wcd weatherd WebBookmarks.webbookmarksd
"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cat > "$work/bootout.c" <<'C'
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>
extern char **environ;
// bootout <label>...: takes each out, trying again for those launchd hasn't loaded yet.
int main(int argc, char **argv) {
    char tool[1024], target[256];
    snprintf(tool, sizeof tool, "%s/bin/launchctl", getenv("SIMULATOR_ROOT") ?: getenv("IPHONE_SIMULATOR_ROOT") ?: "");
    int out = 0;
    for (int pass = 0; pass < 5; pass++) {
        for (int i = 1; i < argc; i++) {
            if (!argv[i]) continue;
            snprintf(target, sizeof target, "user/foreground/com.apple.%s", argv[i]);
            char *args[] = {"launchctl", "bootout", target, NULL};
            pid_t pid;
            int status = -1;
            posix_spawn_file_actions_t quiet;
            posix_spawn_file_actions_init(&quiet);
            posix_spawn_file_actions_addopen(&quiet, 2, "/dev/null", 1, 0);
            if (posix_spawn(&pid, tool, &quiet, NULL, args, environ)) { perror(tool); return 1; }
            waitpid(pid, &status, 0);
            if (status == 0) { argv[i] = NULL; out++; }
        }
        printf("pass %d: %d out\n", pass, out);
        fflush(stdout);
        if (out == argc - 1) break;
        sleep(3);
    }
    for (int i = 1; i < argc; i++) if (argv[i]) printf("left: %s\n", argv[i]);
}
C
xcrun --sdk iphonesimulator clang -target arm64-apple-ios26.0-simulator "$work/bootout.c" -o "$work/bootout"

date "+%T boot"
xcrun simctl boot "$sim" || true
date "+%T boot returned"
# shellcheck disable=SC2086
xcrun simctl spawn "$sim" "$work/bootout" $unused || true
date "+%T unused services out"
xcrun simctl bootstatus "$sim" -b >/dev/null
date "+%T booted"
