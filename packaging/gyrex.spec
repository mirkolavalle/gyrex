# Fedora package. Not to be used by hand: packaging/build-rpm.sh compiles the program and passes
# the version and the folder of the sources.
%global debug_package %{nil}
%global source_date_epoch_from_changelog 0

Name:           gyrex
Version:        %{gyrex_version}
Release:        1%{?dist}
Summary:        360 video player and exporter for Insta360 cameras
License:        GPL-3.0-or-later
URL:            https://github.com/mirkolavalle/gyrex

# Fedora's own FFmpeg cannot decode H.265 and has no x264 or x265. This name is in RPM Fusion, both
# as a package beside Fedora's FFmpeg and as a part of the complete one.
Requires:       libavcodec-freeworld%{?_isa}
# the libraries opened at run time, which rpm cannot see
Requires:       vulkan-loader%{?_isa}
Requires:       libglvnd-egl%{?_isa}
Requires:       libwayland-client%{?_isa}
Requires:       libwayland-egl%{?_isa}
Requires:       libX11%{?_isa}
Requires:       libX11-xcb%{?_isa}
Requires:       libXcursor%{?_isa}
Requires:       libXi%{?_isa}
Requires:       libxkbcommon%{?_isa}
Requires:       libxkbcommon-x11%{?_isa}
Requires:       hicolor-icon-theme
Requires:       shared-mime-info
Recommends:     mesa-vulkan-drivers%{?_isa}
Recommends:     xdg-desktop-portal

%description
360 video player and exporter for Insta360 cameras (.insv files): 360 view
with calibrated lenses, gyroscope stabilization, dynamic stitching, import
from the camera, 360 or flat export with keyframes.

%install
install -Dm755 %{gyrex_program} %{buildroot}%{_bindir}/gyrex
install -Dm644 %{gyrex_source}/packaging/gyrex.desktop %{buildroot}%{_datadir}/applications/gyrex.desktop
install -Dm644 %{gyrex_source}/packaging/gyrex.xml %{buildroot}%{_datadir}/mime/packages/gyrex.xml
install -Dm644 %{gyrex_source}/packaging/gyrex.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/gyrex.svg
install -Dm644 %{gyrex_source}/packaging/gyrex-256.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/gyrex.png
install -Dm644 %{gyrex_source}/packaging/gyrex-32.png %{buildroot}%{_datadir}/icons/hicolor/32x32/apps/gyrex.png
install -Dm644 %{gyrex_source}/packaging/gyrex-24.png %{buildroot}%{_datadir}/icons/hicolor/24x24/apps/gyrex.png
install -Dm644 %{gyrex_source}/packaging/gyrex-16.png %{buildroot}%{_datadir}/icons/hicolor/16x16/apps/gyrex.png
install -Dm644 %{gyrex_source}/LICENSE %{buildroot}%{_licensedir}/gyrex/LICENSE

%files
%license %{_licensedir}/gyrex/LICENSE
%{_bindir}/gyrex
%{_datadir}/applications/gyrex.desktop
%{_datadir}/mime/packages/gyrex.xml
%{_datadir}/icons/hicolor/scalable/apps/gyrex.svg
%{_datadir}/icons/hicolor/256x256/apps/gyrex.png
%{_datadir}/icons/hicolor/32x32/apps/gyrex.png
%{_datadir}/icons/hicolor/24x24/apps/gyrex.png
%{_datadir}/icons/hicolor/16x16/apps/gyrex.png
