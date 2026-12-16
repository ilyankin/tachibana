package io.github.ilyankin.tachibana

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO

internal actual val TachibanaIoDispatcher: CoroutineDispatcher = Dispatchers.IO
