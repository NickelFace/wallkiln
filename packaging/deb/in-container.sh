#!/bin/sh
# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Runs build.sh in a fresh ubuntu:26.04 container that has the source as its working directory.
set -eu
echo 'Acquire::Retries "5";' > /etc/apt/apt.conf.d/80-retries
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    ca-certificates curl git build-essential cmake pkg-config dpkg-dev \
    qt6-base-dev qt6-declarative-dev qt6-webengine-dev libegl-dev
# To a file first: a pipe would hide that the download failed.
curl -sSf --retry 5 --retry-all-errors -o /tmp/rustup.sh https://sh.rustup.rs
sh /tmp/rustup.sh -y --profile minimal
git config --global --add safe.directory "$PWD"
. "$HOME/.cargo/env"
packaging/deb/build.sh
