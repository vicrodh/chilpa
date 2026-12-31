"""I keep architecture names and the published asset contract in one place."""
import platform


def architecture(value=None):
    value = value or platform.machine()
    aliases = {"x86_64": "x86_64", "amd64": "x86_64", "arm64": "aarch64", "aarch64": "aarch64"}
    if value not in aliases:
        raise ValueError(f"Unsupported release architecture: {value}")
    return aliases[value]


def linux_assets(version, arch):
    arch = architecture(arch)
    deb = "amd64" if arch == "x86_64" else "arm64"
    return [f"chilpa-{version}-linux-{arch}.tar.gz", f"chilpa_{version}_{deb}.deb",
            f"chilpa-{version}-1.{arch}.rpm", f"Chilpa-{version}-{arch}.AppImage",
            f"Chilpa-{version}-{arch}.AppImage.zsync", f"MANIFEST-linux-{arch}.json"]


def macos_assets(version, arch):
    arch = architecture(arch)
    return [f"Chilpa-{version}-macos-{arch}.zip", f"Chilpa-{version}-macos-{arch}.dmg",
            f"MANIFEST-macos-{arch}.json"]


# Windows ships for 64-bit x86 only.
WINDOWS_ARCHITECTURES = ("x86_64",)


def windows_assets(version, arch):
    arch = architecture(arch)
    return [f"Chilpa-{version}-windows-{arch}.msi", f"Chilpa-{version}-windows-{arch}.zip",
            f"MANIFEST-windows-{arch}.json"]


REPOSITORY = "vicrodh/chilpa"


def downloads(version, windows_signed=False):
    """The release page's Downloads section. Every file of the asset contract
    above is linked; unpacking fails when the contract changes shape, so a new
    file cannot be left out of the table."""
    base = f"https://github.com/{REPOSITORY}/releases/download/v{version}/"

    def link(label, name):
        return f"[{label}]({base}{name})"

    linux, debian, fedora, macos = {}, {}, {}, {}
    for arch in ("x86_64", "aarch64"):
        tarball, deb, rpm, appimage, _zsync, _manifest = linux_assets(version, arch)
        linux[arch] = f"{link('AppImage', appimage)} · {link('tarball', tarball)}"
        debian[arch], fedora[arch] = link(".deb", deb), link(".rpm", rpm)
        archive, image, _manifest = macos_assets(version, arch)
        macos[arch] = f"{link('DMG', image)} · {link('ZIP', archive)}"
    (windows_arch,) = WINDOWS_ARCHITECTURES
    installer, portable, _manifest = windows_assets(version, windows_arch)
    windows = {windows_arch: f"{link('MSI', installer)} · {link('portable ZIP', portable)}"}
    flatpak = {"x86_64": f"[Install](https://pkgs.chilpa.app/flatpak/app.chilpa.Chilpa.flatpakref) · {link('bundle', f'Chilpa-{version}-x86_64.flatpak')}"}

    def row(system, files):
        return f"| {system} | {files.get('x86_64', '')} | {files.get('aarch64', '')} |"

    def both(command):
        return {"x86_64": command, "aarch64": command}

    signing = ("The Windows builds are signed by SignPath Foundation." if windows_signed else
               "The Windows builds are not code-signed yet, so SmartScreen asks before the first start.")
    rows = [row("Windows", windows), row("macOS (Intel, Apple Silicon)", macos), row("Linux", linux), row("Debian, Ubuntu", debian),
            row("Fedora, RHEL, openSUSE", fedora), row("Flatpak", flatpak), row("Arch", both("`yay -S chilpa-bin`")),
            row("Gentoo, with the [overlay](https://github.com/vicrodh/chilpa-overlay)", both("`emerge chilpa-bin`"))]
    return "\n".join([
        "## Downloads",
        "",
        "The quickest way, on Linux and macOS, installs or updates Chilpa for your user:",
        "",
        "```",
        "curl -fsSL --proto '=https' https://chilpa.app/install.sh | bash",
        "```",
        "",
        "| System | x86_64 | ARM64 |",
        "| --- | --- | --- |",
        *rows,
        "",
        "If macOS refuses to open the app, run `xattr -dr com.apple.quarantine ~/Applications/Chilpa.app` once."
        f" {signing}"
        f" Checksums are in {link('SHA256SUMS', 'SHA256SUMS')} and {link('SHA256SUMS-flatpak', 'SHA256SUMS-flatpak')}."
        f" Repositories, signing keys and uninstalling are in [INSTALL.md](https://github.com/{REPOSITORY}/blob/main/INSTALL.md).",
    ])
