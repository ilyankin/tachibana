package io.github.ilyankin.tachibana

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers

internal actual val TachibanaIoDispatcher: CoroutineDispatcher = Dispatchers.IO
