package app.mapsloth.platform

import app.mapsloth.app.Main
import app.mapsloth.bridge.SecretStore

/** Knows the composition root, and isn't named after its port. */
class Vault(val main: Main) : SecretStore
