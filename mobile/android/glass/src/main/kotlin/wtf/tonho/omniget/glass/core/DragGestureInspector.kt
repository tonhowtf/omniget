/*
 * Copyright 2025 Kyant (https://github.com/Kyant0/AndroidLiquidGlass)
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 * Medcxy 改过：从 AndroidLiquidGlass catalog（kmp 分支 65ab177e）app/.../catalog/utils/DragGestureInspector.kt 复制；只改了包名。
 *
 * OmniGet 改过：从 medcxy-v7 apps/android/glass 搬来（那边的改动说明见上一段），包名改成 wtf.tonho.omniget.glass。
 */
package wtf.tonho.omniget.glass.core

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.util.fastFirstOrNull

internal suspend fun PointerInputScope.inspectDragGestures(
  onDragStart: (down: PointerInputChange) -> Unit = {},
  onDragEnd: (change: PointerInputChange) -> Unit = {},
  onDragCancel: () -> Unit = {},
  onDrag: (change: PointerInputChange, dragAmount: Offset) -> Unit
) {
  awaitEachGesture {
    val initialDown = awaitFirstDown(false, PointerEventPass.Initial)

    val down = awaitFirstDown(false)
    val drag = initialDown

    onDragStart(down)
    onDrag(drag, Offset.Zero)
    val upEvent =
      drag(
        pointerId = drag.id,
        onDrag = { onDrag(it, it.positionChange()) }
      )
    if (upEvent == null) {
      onDragCancel()
    } else {
      onDragEnd(upEvent)
    }
  }
}

private suspend inline fun AwaitPointerEventScope.drag(
  pointerId: PointerId,
  onDrag: (PointerInputChange) -> Unit
): PointerInputChange? {
  val isPointerUp = currentEvent.changes.fastFirstOrNull { it.id == pointerId }?.pressed != true
  if (isPointerUp) {
    return null
  }
  var pointer = pointerId
  while (true) {
    val change = awaitDragOrUp(pointer) ?: return null
    if (change.isConsumed) {
      return null
    }
    if (change.changedToUpIgnoreConsumed()) {
      return change
    }
    onDrag(change)
    pointer = change.id
  }
}

private suspend inline fun AwaitPointerEventScope.awaitDragOrUp(
  pointerId: PointerId
): PointerInputChange? {
  var pointer = pointerId
  while (true) {
    val event = awaitPointerEvent()
    val dragEvent = event.changes.fastFirstOrNull { it.id == pointer } ?: return null
    if (dragEvent.changedToUpIgnoreConsumed()) {
      val otherDown = event.changes.fastFirstOrNull { it.pressed }
      if (otherDown == null) {
        return dragEvent
      } else {
        pointer = otherDown.id
      }
    } else {
      val hasDragged = dragEvent.previousPosition != dragEvent.position
      if (hasDragged) {
        return dragEvent
      }
    }
  }
}
