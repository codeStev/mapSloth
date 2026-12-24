package app.mapsloth.platform

import android.app.Activity
import android.os.Bundle
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import android.print.PrintManager
import app.mapsloth.bridge.Printer
import java.io.File
import java.io.IOException

/** Android's print dialog, given the PDF as it is: its pages are laid out for the paper already. */
class SystemPrinter(private val activity: Activity) : Printer {
    override fun print(pdf: File) {
        val manager = activity.getSystemService(PrintManager::class.java)
        manager.print(pdf.nameWithoutExtension, PdfPages(pdf), PrintAttributes.Builder().build())
    }
}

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
