// What glows in the dark on Forge 1.13.2, which has no Mixin: each player renderer
// adds GlowLayer at the end of its constructor, and the cape layer's draw of the cape becomes
// GlowLayer.cape, which draws it and then its glow. Each rewrite only adds or swaps calls,
// never a branch. Methods are named by SRG name, which the game runs with.
var ASMAPI = Java.type('net.minecraftforge.coremod.api.ASMAPI');
var Opcodes = Java.type('org.objectweb.asm.Opcodes');
var InsnList = Java.type('org.objectweb.asm.tree.InsnList');
var InsnNode = Java.type('org.objectweb.asm.tree.InsnNode');
var MethodInsnNode = Java.type('org.objectweb.asm.tree.MethodInsnNode');
var TypeInsnNode = Java.type('org.objectweb.asm.tree.TypeInsnNode');
var VarInsnNode = Java.type('org.objectweb.asm.tree.VarInsnNode');

var GLOW = 'to/fenek/skins/game/GlowLayer';
var RENDER_PLAYER = 'net/minecraft/client/renderer/entity/RenderPlayer';
var MODEL_PLAYER = 'net/minecraft/client/renderer/entity/model/ModelPlayer';
var PLAYER = 'Lnet/minecraft/client/entity/AbstractClientPlayer;';
// The constructor every other one calls: (RenderManager, slim).
var MAKE = '(Lnet/minecraft/client/renderer/entity/RenderManager;Z)V';

function initializeCoreMod() {
  return {
    fenekskins_glow_layer: {
      target: { type: 'CLASS', name: 'net.minecraft.client.renderer.entity.RenderPlayer' },
      transformer: function (node) {
        // RenderLivingBase.addLayer
        var add = ASMAPI.mapMethod('func_177094_a');
        for (var m = 0; m < node.methods.size(); m++) {
          var method = node.methods.get(m);
          if (method.name !== '<init>' || method.desc !== MAKE) {
            continue;
          }
          var insns = method.instructions.toArray();
          for (var i = 0; i < insns.length; i++) {
            if (insns[i].getOpcode() !== Opcodes.RETURN) {
              continue;
            }
            var call = new InsnList();
            call.add(new VarInsnNode(Opcodes.ALOAD, 0));
            call.add(new TypeInsnNode(Opcodes.NEW, GLOW));
            call.add(new InsnNode(Opcodes.DUP));
            call.add(new VarInsnNode(Opcodes.ALOAD, 0));
            call.add(
              new MethodInsnNode(
                Opcodes.INVOKESPECIAL,
                GLOW,
                '<init>',
                '(L' + RENDER_PLAYER + ';)V',
                false
              )
            );
            call.add(
              new MethodInsnNode(
                Opcodes.INVOKEVIRTUAL,
                RENDER_PLAYER,
                add,
                '(Lnet/minecraft/client/renderer/entity/layers/LayerRenderer;)Z',
                false
              )
            );
            call.add(new InsnNode(Opcodes.POP));
            method.instructions.insertBefore(insns[i], call);
          }
          method.maxStack = method.maxStack + 4;
        }
        return node;
      },
    },
    fenekskins_glow_cape: {
      target: { type: 'CLASS', name: 'net.minecraft.client.renderer.entity.layers.LayerCape' },
      transformer: function (node) {
        // ModelPlayer.renderCape(scale)
        var cape = ASMAPI.mapMethod('func_178728_c');
        for (var m = 0; m < node.methods.size(); m++) {
          var method = node.methods.get(m);
          // The draw for a player: its first argument is the player.
          if (method.desc.indexOf('(' + PLAYER) !== 0) {
            continue;
          }
          var insns = method.instructions.toArray();
          for (var i = 0; i < insns.length; i++) {
            var insn = insns[i];
            if (
              insn.getOpcode() !== Opcodes.INVOKEVIRTUAL ||
              insn.owner !== MODEL_PLAYER ||
              insn.name !== cape ||
              insn.desc !== '(F)V'
            ) {
              continue;
            }
            var call = new InsnList();
            call.add(new VarInsnNode(Opcodes.ALOAD, 1));
            call.add(
              new MethodInsnNode(
                Opcodes.INVOKESTATIC,
                GLOW,
                'cape',
                '(L' + MODEL_PLAYER + ';F' + PLAYER + ')V',
                false
              )
            );
            method.instructions.insertBefore(insn, call);
            method.instructions.remove(insn);
            method.maxStack = method.maxStack + 1;
            // How fast the player walks and its age, as the draw starts with them.
            var moves = new InsnList();
            moves.add(new VarInsnNode(Opcodes.FLOAD, 3));
            moves.add(new VarInsnNode(Opcodes.FLOAD, 5));
            moves.add(new MethodInsnNode(Opcodes.INVOKESTATIC, GLOW, 'moves', '(FF)V', false));
            method.instructions.insert(moves);
          }
        }
        return node;
      },
    },
  };
}
