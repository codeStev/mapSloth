package app.mapsloth.platform

import android.app.Activity
import android.os.Bundle
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintAttributes.MediaSize
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import android.print.PrintManager
import app.mapsloth.bridge.PrintPaper
import app.mapsloth.bridge.Printer
import java.io.File
import java.io.IOException
import kotlin.math.abs

/** Android's print dialog, given the PDF as it is: its pages are laid out for the paper already. */
class SystemPrinter(private val activity: Activity) : Printer {
    override fun print(pdf: File, paper: PrintPaper?) {
        val manager = activity.getSystemService(PrintManager::class.java)
        manager.print(pdf.nameWithoutExtension, PdfPages(pdf), attributes(paper))
    }
}

/** What the print dialog starts with for [paper]: its size and how it is turned over. */
fun attributes(paper: PrintPaper?): PrintAttributes {
    val attributes = PrintAttributes.Builder()
    if (paper == null) return attributes.build()
    attributes.setDuplexMode(
        when {
            !paper.twoSided -> PrintAttributes.DUPLEX_MODE_NONE
            paper.shortEdge -> PrintAttributes.DUPLEX_MODE_SHORT_EDGE
            else -> PrintAttributes.DUPLEX_MODE_LONG_EDGE
        },
    )
    val near = { mils: Int, mm: Double -> abs(mils / MILS_PER_MM - mm) < 1 }
    SIZES.find { near(it.widthMils, paper.width) && near(it.heightMils, paper.height) }?.let(attributes::setMediaSize)
    return attributes.build()
}

private const val MILS_PER_MM = 1000 / 25.4

/** The papers print mode offers. */
private val SIZES = listOf(
    MediaSize.ISO_A3,
    MediaSize.ISO_A4,
    MediaSize.ISO_A5,
    MediaSize.NA_LETTER,
    MediaSize.NA_LEGAL,
    MediaSize.NA_TABLOID,
)

/** [pdf] for the print dialog: the same pages whatever is chosen there. */
class PdfPages(private val pdf: File) : PrintDocumentAdapter() {
    override fun onLayout(
        old: PrintAttributes?,
        new: PrintAttributes,
        cancel: CancellationSignal,
        callback: LayoutResultCallback,
        extras: Bundle?,
    ) {
        if (cancel.isCanceled) return callback.onLayoutCancelled()
        val info = PrintDocumentInfo.Builder(pdf.name)
            .setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT)
            .setPageCount(PrintDocumentInfo.PAGE_COUNT_UNKNOWN)
            .build()
        callback.onLayoutFinished(info, false)
    }

    override fun onWrite(
        pages: Array<out PageRange>,
        destination: ParcelFileDescriptor,
        cancel: CancellationSignal,
        callback: WriteResultCallback,
    ) {
        try {
            ParcelFileDescriptor.AutoCloseOutputStream(destination).use { out ->
                pdf.inputStream().use { it.copyTo(out) }
            }
        } catch (e: IOException) {
            return callback.onWriteFailed(e.message)
        }
        callback.onWriteFinished(arrayOf(PageRange.ALL_PAGES))
    }
}
