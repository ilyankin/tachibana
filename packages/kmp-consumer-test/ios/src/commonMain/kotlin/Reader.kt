package io.github.ilyankin.consumer

import io.github.ilyankin.tachibana.TachibanaEngine
import io.github.ilyankin.tachibana.TachibanaSudachi

fun checkReader(): Boolean =
    TachibanaEngine.contractSchemaVersion == 2u && TachibanaSudachi.isCompiledIn()
