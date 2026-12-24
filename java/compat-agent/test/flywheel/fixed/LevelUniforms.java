package dev.engine_room.flywheel.backend.engine.uniform;

/** Stands in for Flywheel's numbers about the world, once its size is right. */
public final class LevelUniforms {
    private static final int SIZE = 16 * 4 + 4 * 13;
    static final UniformBuffer BUFFER = new UniformBuffer(4, SIZE);

    public static void main(String[] args) {
        System.out.println("size " + BUFFER.size);
    }
}
