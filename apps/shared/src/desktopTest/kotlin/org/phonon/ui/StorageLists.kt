package org.phonon.ui

import java.io.File

/**
 * Storage's lists are what these folders hold now. [StorageModel] is one for the whole app and reads the
 * folders on a thread of its own, so on a busy machine a test saw the list the test before it had left,
 * and clicked on files of a folder already gone (audit a4-11).
 */
internal fun storageListsAre(received: File, recordings: File, outbox: File? = null): Boolean =
    StorageModel.received.map { it.file.path }.toSet() == StorageModel.scanReceived(received).map { it.file.path }.toSet() &&
        StorageModel.recordings.map { it.file.path }.toSet() == StorageModel.scanRecordings(recordings).map { it.file.path }.toSet() &&
        (outbox == null || StorageModel.outbox.map { it.file.path }.toSet() == StorageModel.scanOutbox(outbox).map { it.file.path }.toSet())
