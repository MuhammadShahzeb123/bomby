"""Write the original notices for the exact Cargo packages used in this build."""
import json
import subprocess
from collections import defaultdict
from pathlib import Path


def manifests():
    version = subprocess.check_output(["rustc", "-vV"], text=True)
    host = next(line[6:] for line in version.splitlines() if line.startswith("host: "))
    metadata = subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1",
        "--filter-platform", host,
    ])
    return [p for p in json.loads(metadata)["packages"] if p["source"]]


def main():
    packages = manifests()
    sources = {p["name"]: Path(p["manifest_path"]).parent for p in packages}
    # These four archives reference a standard license in Cargo.toml without
    # bundling a copy. Use the same text distributed by their sibling crates.
    fallback = {
        "fxhash": sources["html5ever"] / "LICENSE-APACHE",
        "mac": sources["html5ever"] / "LICENSE-APACHE",
        "match_token": sources["html5ever"] / "LICENSE-APACHE",
        "selectors": sources["cssparser"] / "LICENSE",
    }
    texts = defaultdict(list)
    print("Bomby third-party Rust packages, including build tools")
    print("The bundled SQLite amalgamation is in the public domain.")
    print("See https://sqlite.org/copyright.html\n")
    for p in sorted(packages, key=lambda x: (x["name"], x["version"])):
        name, version = p["name"], p["version"]
        package = f"{name} {version}"
        print(f"{package} ({p['license']})")
        print(f"  https://crates.io/api/v1/crates/{name}/{version}/download")
        files = sorted(path for path in Path(p["manifest_path"]).parent.iterdir()
                       if path.is_file() and path.name.lower().startswith(
                           ("license", "notice", "copying", "copyright")))
        if not files:
            files = [fallback[name]]
        for path in files:
            texts[path.read_text(encoding="utf-8").strip()].append(package)
    for text, names in texts.items():
        print("\n" + "-" * 72 + "\n")
        print(", ".join(names))
        print("\n" + text)


if __name__ == "__main__":
    main()
