#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Margen67
#
# The checks of CI on a Linux computer (or WSL), and the Rust tests against the installed game, which CI has not.
#   tests/check.sh         all of them
#   tests/check.sh rust    format, and clippy for the three builds
#   tests/check.sh game    cargo test with the libraries of every Garry's Mod and dedicated server found
#   tests/check.sh lua     lint, format and type-check; the tools are downloaded once, to ~/.cache/wl-tools
# Formatting changes the files. GMOD_DIR is a garrysmod folder to use too, as for build.sh.
set -eu
cd "$(dirname "${0}")/.."
REPO="${PWD}"
TOOLS="${HOME}/.cache/wl-tools"
export PATH="${HOME}/.cargo/bin:${PATH}"
LOGS="$(mktemp -d)"
trap 'rm -rf "${LOGS}"' EXIT

rust() {
    cargo fmt
    local n=0 failed=0 jobs=() features
    for features in "--all-targets" "--no-default-features --features server" "--no-default-features --features client"; do
        n=$((n + 1))
        # shellcheck disable=SC2086 # several arguments
        RUSTFLAGS="-D warnings" CARGO_TARGET_DIR="${HOME}/.cache/wl-clippy${n}" \
            cargo clippy --release --locked ${features} > "${LOGS}/clippy${n}" 2>&1 &
        jobs+=("${!}")
    done
    for n in "${!jobs[@]}"; do
        if ! wait "${jobs[${n}]}"; then
            failed=1
            cat "${LOGS}/clippy$((n + 1))"
        fi
    done
    return "${failed}"
}

# Sets a variable, unless it is set, to the first of the files that is in the game's folder.
use() {
    local name="${1}" folder="${2}" file
    shift 2
    for file in "${@}"; do
        if [ -z "${!name:-}" ] && [ -f "${folder}/${file}" ]; then
            export "${name}=${folder}/${file}"
            echo "${name}=${!name}"
        fi
    done
}

game() {
    local common="${HOME}/.local/share/Steam/steamapps/common" folder branch engine=bin/linux64 mod=garrysmod/bin/linux64
    for folder in "${GMOD_DIR:+${GMOD_DIR}/..}" "${common}/GarrysModDS" "${common}/GarrysMod"; do
        if [ -z "${folder}" ] || [ ! -f "${folder}/garrysmod/garrysmod.ver" ]; then
            continue
        fi
        branch=X86_64
        if grep -q '^dev' "${folder}/garrysmod/garrysmod.ver"; then
            branch=X64
        fi
        echo "${folder}: $(tr -s '\r\n' ' ' < "${folder}/garrysmod/garrysmod.ver")"
        use "SERVER_SO_${branch}" "${folder}" "${mod}/server_srv.so" "${mod}/server.so"
        use "CLIENT_SO_${branch}" "${folder}" "${mod}/client_client.so" "${mod}/client.so"
        use "ENGINE_SO_${branch}" "${folder}" "${engine}/engine_srv.so" "${engine}/engine.so" "${engine}/engine_client.so"
        use "VPHYSICS_SO_${branch}" "${folder}" "${engine}/vphysics_srv.so" "${engine}/vphysics.so" "${engine}/vphysics_client.so"
        if [ "${branch}" = X86_64 ]; then
            use SERVER_SO_X86_64_CLIENT "${folder}" "${mod}/server_client.so"
        fi
    done
    local status=0
    CARGO_TARGET_DIR="${HOME}/.cache/waterleveler-target" cargo test --locked -- --nocapture > "${LOGS}/test" 2>&1 || status=1
    if [ "${status}" -ne 0 ]; then
        cat "${LOGS}/test"
    fi
    # A test that skips itself counts as passed.
    grep -o '[A-Za-z_0-9]* not set; skipping' "${LOGS}/test" | sort | uniq -c | sed 's/^/NOT TESTED:/' || true
    grep 'test result' "${LOGS}/test" || true
    return "${status}"
}

lua() {
    local work="${TOOLS}/ws" version tag repository
    mkdir -p "${work}"
    if [ ! -x "${TOOLS}/glualint/glualint" ]; then
        tag="$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/FPtje/GLuaFixer/releases/latest)"
        tag="${tag##*/}"
        curl -fsSL -o "${TOOLS}/glualint.zip" \
            "https://github.com/FPtje/GLuaFixer/releases/download/${tag}/glualint-${tag}-x86_64-linux.zip"
        unzip -qo "${TOOLS}/glualint.zip" -d "${TOOLS}/glualint"
    fi
    if [ ! -x "${TOOLS}/luals/bin/lua-language-server" ]; then
        version="$(sed -n 's/^ *LUALS_VERSION: *//p' .github/workflows/build.yml)"
        mkdir -p "${TOOLS}/luals"
        curl -fsSL "https://github.com/LuaLS/lua-language-server/releases/download/${version}/lua-language-server-${version}-linux-x64.tar.gz" \
            | tar -xz -C "${TOOLS}/luals"
    fi
    for repository in CFC-Servers/gmod_luals_workflow luttje/glua-api-snippets CFC-Servers/luals_gmod_include; do
        if [ ! -d "${work}/${repository#*/}" ]; then
            git clone -q --depth 1 "https://github.com/${repository}" "${work}/${repository#*/}"
        fi
    done
    if [ "$(git -C "${work}/glua-api-snippets" branch --show-current)" != lua-language-server-addon ]; then
        git -C "${work}/glua-api-snippets" fetch -q --depth 1 origin lua-language-server-addon
        git -C "${work}/glua-api-snippets" checkout -q -B lua-language-server-addon FETCH_HEAD
    fi

    local failed=0
    "${TOOLS}/glualint/glualint" lint . || failed=1
    # It drops some parentheses that are needed (see CLAUDE.md): look at what it changed.
    "${TOOLS}/glualint/glualint" --pretty-print-files addons tests > /dev/null
    find addons tests -name '*.lua' -exec sed -i '1s/^\xEF\xBB\xBF//' {} +
    git diff --stat -- '*.lua'

    # Only the Lua: the builds have other files that it would read.
    rm -rf "${work}/project" "${work}/luals_output"
    mkdir -p "${work}/project/tests"
    cp -r addons .luarc.json .editorconfig glualint.json "${work}/project/"
    cp -r tests/live "${work}/project/tests/"
    cd "${work}"
    sed -e "s#{{WORKSPACE}}#${work}#g" -e "s#{{STYLE_CHECK_STATUS}}#Any#g" gmod_luals_workflow/luals_config.json > luals_config.json
    "${TOOLS}/luals/bin/lua-language-server" --configpath="${work}/luals_config.json" --loglevel=warn \
        --logpath="${work}/luals_output" --check_format=json --check="${work}/project" > "${LOGS}/luals" || true
    if [ ! -f luals_output/check.json ]; then
        cat "${LOGS}/luals"
        failed=1
    else
        python3 gmod_luals_workflow/check_parser.py < luals_output/check.json > "${LOGS}/problems" || failed=1
        if grep '^::' "${LOGS}/problems"; then
            failed=1
        fi
    fi
    cd "${REPO}"
    return "${failed}"
}

if [ "${#}" -eq 0 ]; then
    set -- rust game lua
fi
failed=0
for part in "${@}"; do
    echo "== ${part}"
    # In a process of its own: after `||` a function would go on after an error.
    (
        set -e
        case "${part}" in
            rust) rust ;;
            game) game ;;
            lua) lua ;;
            *)
                echo "there are rust, game and lua" >&2
                exit 2
                ;;
        esac
    ) &
    if wait "${!}"; then
        echo "${part}: passed"
    else
        echo "${part}: FAILED"
        failed=1
    fi
done
exit "${failed}"
