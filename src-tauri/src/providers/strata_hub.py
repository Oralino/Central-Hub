"""Central Hub's helper for starting Strata models (T-038). The hub writes this file next to its
data and runs it with Strata's own Python, so Strata's current code applies its own rules; the
hub copies none of them. It installs, downloads and starts nothing. Usage:

  python strata_hub.py <strata control dir> models
      The installed rows of the list Strata's own Load form uses, as JSON.
  python strata_hub.py <strata control dir> prepare launch <launch flags>
      Runs Strata's `strata launch` CLI with Runner.run switched to start=False: Strata writes
      the run config and the launch-<preset> profile and stops before the model starts. The hub
      then starts that profile with `strata runtime start --die-with-pid`.

Exit 90 means Strata changed the code this relies on, so the hub can say so instead of guessing.
"""
import inspect
import json
import sys

# Strata offers Loop (2 steps) for this family only (its launch form, 2026-12).
LOOP_FAMILIES = {"qwen4-35b-a3b"}


def changed(what):
    print(json.dumps({"ok": False, "hub_error": "strata_changed", "what": what}))
    sys.exit(90)


def models():
    try:
        from strata_cli.launch import catalog
        rows = [r for r in catalog.Catalog().rows() if r.installed and not r.custom]
        out = [
            {
                "id": r.id,
                "family": r.family,
                "familyTitle": r.family_title,
                "model": r.model,
                "needVramGb": float(r.need_vram_gb),
                "needRamGb": float(r.need_ram_gb),
                "fitGb": float(r.fit_gb),
                "images": bool(r.images),
                "loop": r.family in LOOP_FAMILIES,
            }
            for r in rows
        ]
    except (ImportError, AttributeError, TypeError) as e:
        changed(f"catalog: {e}")
    print(json.dumps(out))


def prepare(args):
    try:
        from strata_cli.launch import runner
        run = runner.Runner.run
    except (ImportError, AttributeError) as e:
        changed(f"runner: {e}")
    if "start" not in inspect.signature(run).parameters:
        changed("Runner.run has no start parameter")

    def prepare_only(self, *, start=True):
        return run(self, start=False)

    runner.Runner.run = prepare_only
    from strata_cli.cli import main
    sys.exit(main(args))


def hand_over():
    """Runs this helper again in a newer Control that `strata update` installed, as `strata.py`
    itself does (strata_cli.handover): the Terminal at the given folder may be older than the
    Control Strata now runs, and the run config must come from the one that starts it."""
    try:
        import os
        import subprocess

        import strata_cli
        from strata_cli import handover
    except ImportError:
        return  # an older Strata without hand-over: run as is
    if os.environ.get(handover.ENV_GUARD):
        return  # already the Control it handed over to
    try:
        folder, _version, _problem = handover.find_target(strata_cli.version())
    except Exception:  # noqa: BLE001 - never the reason the helper fails
        return
    if folder is None:
        return
    command = [str(handover.bundled_python(folder)), "-E", "-s", "-X", "utf8", __file__, str(folder), *sys.argv[2:]]
    sys.exit(subprocess.call(command, env=handover._child_env(os.environ)))


def entry():
    if len(sys.argv) < 3:
        print("usage: strata_hub.py <control dir> models | prepare launch ...", file=sys.stderr)
        sys.exit(2)
    sys.path.insert(0, sys.argv[1])
    hand_over()
    command = sys.argv[2]
    if command == "models":
        models()
    elif command == "prepare" and sys.argv[3:4] == ["launch"]:
        prepare(sys.argv[3:])
    else:
        print(f"strata_hub.py: unknown command {command}", file=sys.stderr)
        sys.exit(2)


entry()
