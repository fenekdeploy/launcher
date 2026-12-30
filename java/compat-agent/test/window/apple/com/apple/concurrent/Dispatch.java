package com.apple.concurrent;

import java.util.concurrent.Executor;

/** A stand-in of the class Java 8 has on a Mac: runs what it is given on "main" and waits. */
public final class Dispatch {
    private static final Dispatch ONE = new Dispatch();

    public static Dispatch getInstance() {
        return ONE;
    }

    public Executor getBlockingMainQueueExecutor() {
        return new Executor() {
            @Override
            public void execute(Runnable task) {
                Thread main = new Thread(task, "main");
                main.start();
                try {
                    main.join();
                } catch (InterruptedException e) {
                    throw new IllegalStateException(e);
                }
            }
        };
    }
}
