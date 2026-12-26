package xyz.nulldev.ts.config

/*
 * Copyright (C) Contributors to the Suwayomi project
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// tankobon: the sidecar is always given its data folder (--data sets the property below), so the per-OS default
// (the appdirs library, which pulls in JNA) is gone.

const val CONFIG_PREFIX = "suwayomi.tachidesk.config"

val ApplicationRootDir: String
    get(): String {
        return System.getProperty(
            "$CONFIG_PREFIX.server.rootDir",
            System.getProperty("user.home") + "/.local/share/tankobon-bridge",
        )
    }
