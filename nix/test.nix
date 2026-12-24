# A VM that runs delune from the module and checks it serves its API and web UI, and that
# deploying a commit that doesn't change the server leaves it running.
self:
{
  name = "delune";

  nodes.machine =
    { lib, ... }:
    {
      imports = [ self.nixosModules.delune ];
      services.delune = {
        enable = true;
        libraryDir = "/srv/music";
      };
      systemd.tmpfiles.rules = [ "d /srv/music 0775 delune delune -" ];

      system.switch.enable = true;
      specialisation.next.configuration = {
        environment.etc."delune/deployed/commit".text =
          lib.mkForce "564744c5af0c37d1258c48e2e49f4a2c22b7ab6d";
      };
    };

  testScript = ''
    machine.wait_for_unit("delune.service")
    machine.wait_for_open_port(7474)
    machine.succeed("curl -sf http://127.0.0.1:7474/api/v1/health | grep -q '\"status\":\"ok\"'")
    machine.succeed("curl -sf http://127.0.0.1:7474/ | grep -q '<div id=\"root\">'")
    machine.succeed("curl -sf http://127.0.0.1:7474/manifest.webmanifest | grep -q delune")

    pid = machine.succeed("systemctl show -P MainPID delune.service")
    machine.succeed("/run/current-system/specialisation/next/bin/switch-to-configuration test")
    machine.succeed("curl -sf http://127.0.0.1:7474/api/v1/health | grep -q '\"commit\":\"564744c'")
    assert pid == machine.succeed("systemctl show -P MainPID delune.service"), "delune restarted"
  '';
}
