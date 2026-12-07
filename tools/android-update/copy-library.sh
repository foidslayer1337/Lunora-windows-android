#!/system/bin/sh
set -eu
set -o pipefail

old=${1:-}
case "$old" in pl.bigp.player|pl.bigp.player.parallel) ;; *) exit 1 ;; esac
new=pl.bigp.player.mobile
profile=app_webview/Default
run-as "$old" id >/dev/null
run-as "$new" id >/dev/null

# Copy a closed Chromium database so the log and table files describe the same state.
am force-stop "$old"
am force-stop "$new"
if ! run-as "$old" test -d "$profile/Local Storage" && ! run-as "$old" test -d "$profile/IndexedDB"; then
    echo "Nie znaleziono zapisanej biblioteki w starej Lunorze."
    exit 0
fi
if run-as "$new" test -e "$profile"; then
    echo "Nowa Lunora ma juz profil. Kopiowanie zatrzymane, zeby zachowac obie biblioteki."
    exit 2
fi

run-as "$new" mkdir -p app_webview
stage=$(run-as "$new" mktemp -d app_webview/lunora-import.XXXXXX)
trap 'run-as "$new" rm -rf "$stage"' EXIT

run-as "$old" sh -ec '
    cd app_webview/Default
    set --
    for dir in "Local Storage" IndexedDB; do
        if [ -d "$dir" ]; then set -- "$@" "$dir"; fi
    done
    tar -cf - "$@"
' | run-as "$new" tar -xf - -C "$stage"

# Install both databases together. The original app's files never leave its device.
run-as "$new" mv -T "$stage" "$profile"
echo "Skopiowano biblioteke do Lunory Mobile. Stara aplikacja zachowala swoje dane."
