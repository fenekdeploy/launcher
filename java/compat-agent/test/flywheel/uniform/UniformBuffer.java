package dev.engine_room.flywheel.backend.engine.uniform;

/** Stands in for Flywheel's buffer: it keeps the size it was asked for. */
class UniformBuffer {
    final int size;

    UniformBuffer(int index, int size) {
        this.size = size;
    }
}
