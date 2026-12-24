package app.mapsloth.ui

import uniffi.mapsloth_session.AssetItem
import uniffi.mapsloth_session.Drops

/** A panel widget's assets or colours, and what can be done with them. */
data class TileList(val id: String, val items: List<AssetItem>, val removable: Boolean, val drops: Drops)

/** The entry an asset can be put into: the only one, or the chosen one (not the "+"). */
fun TileList.slot(): Int? {
    if (drops != Drops.ITEMS) return null
    val index = if (items.size == 1) 0 else items.indexOfFirst { it.selected }
    return index.takeIf { it >= 0 && !items[it].adds }
}
