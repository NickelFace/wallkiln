#!/bin/sh
# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Runs build.sh in a fresh ubuntu:26.04 container that has the source as its working directory.
set -eu
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    ca-certificates curl git build-essential cmake pkg-config dpkg-dev \
    qt6-base-dev qt6-declarative-dev qt6-webengine-dev libegl-dev
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
git config --global --add safe.directory "$PWD"
. "$HOME/.cargo/env"
packaging/deb/build.sh
