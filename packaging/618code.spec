# The .rpm of a release, from files that are built already: packaging/linux.sh
# says where they are. rpm finds by itself which libraries the app links, and asks
# for those, not for packages, which each distribution calls otherwise.

%global debug_package %{nil}
%global _build_id_links none
# As it was built and tested: nothing is stripped or packed again.
%global __os_install_post %{nil}

Name: 618code
Version: %{app_version}
Release: 1
Summary: Drives several coding agents at once
License: GPL-3.0-only
URL: https://github.com/re-ton618/618code

%description
618code drives several coding agents at once, each in a tab that tiles and
tears off. The agents are OMP's and Pi's, one of which has to be installed.

%install
cp -a %{tree}/. %{buildroot}/

%files
/usr/bin/618code
/usr/lib/com.code618.app
/usr/share/applications/com.code618.app.desktop
/usr/share/icons/hicolor/256x256/apps/com.code618.app.png
/usr/share/metainfo/com.code618.app.metainfo.xml
