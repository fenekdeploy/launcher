// What glows in the dark on Forge 1.14.2 to 1.16.4, which has no Mixin: each player
// renderer adds GlowLayer at the end of its constructor, as the Mixin of 1.16.5 on does, and
// the cape layer's draw of the cape becomes GlowLayer.cape, which also takes the layer's own
// arguments and draws the cape waving, then its glow. Each rewrite only adds or swaps calls,
// never a branch. Methods are named by SRG name, which the game
// runs with; the jar's GlowLayer is the one for its release's way of drawing.
var ASMAPI = Java.type('net.minecraftforge.coremod.api.ASMAPI');
var Opcodes = Java.type('org.objectweb.asm.Opcodes');
var Type = Java.type('org.objectweb.asm.Type');
var InsnList = Java.type('org.objectweb.asm.tree.InsnList');
var InsnNode = Java.type('org.objectweb.asm.tree.InsnNode');
var MethodInsnNode = Java.type('org.objectweb.asm.tree.MethodInsnNode');
var TypeInsnNode = Java.type('org.objectweb.asm.tree.TypeInsnNode');
var VarInsnNode = Java.type('org.objectweb.asm.tree.VarInsnNode');

var GLOW = 'to/fenek/skins/game/GlowLayer';
var PLAYER_RENDERER = 'net/minecraft/client/renderer/entity/PlayerRenderer';
var PLAYER_MODEL = 'net/minecraft/client/renderer/entity/model/PlayerModel';
var CAPE_LAYER = 'net/minecraft/client/renderer/entity/layers/CapeLayer';
// The constructor every other one calls: (EntityRendererManager, slim).
var MAKE = '(Lnet/minecraft/client/renderer/entity/EntityRendererManager;Z)V';

function initializeCoreMod() {
  return {
    fenekskins_glow_layer: {
      target: { type: 'CLASS', name: 'net.minecraft.client.renderer.entity.PlayerRenderer' },
      transformer: function (node) {
        // LivingRenderer.addLayer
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
                '(Lnet/minecraft/client/renderer/entity/IEntityRenderer;)V',
                false
              )
            );
            call.add(
              new MethodInsnNode(
                Opcodes.INVOKEVIRTUAL,
                PLAYER_RENDERER,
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
      target: { type: 'CLASS', name: 'net.minecraft.client.renderer.entity.layers.CapeLayer' },
      transformer: function (node) {
        // PlayerModel.renderCloak: 1.14's, then 1.15 on's.
        var names = [ASMAPI.mapMethod('func_178728_c'), ASMAPI.mapMethod('func_228289_b_')];
        for (var m = 0; m < node.methods.size(); m++) {
          var method = node.methods.get(m);
          if ((method.access & Opcodes.ACC_STATIC) !== 0) {
            continue;
          }
          var insns = method.instructions.toArray();
          for (var i = 0; i < insns.length; i++) {
            var insn = insns[i];
            if (
              insn.getOpcode() !== Opcodes.INVOKEVIRTUAL ||
              insn.owner !== PLAYER_MODEL ||
              names.indexOf(insn.name) < 0
            ) {
              continue;
            }
            // GlowLayer.cape(the draw's own model and arguments, this, and the layer's arguments).
            var args = Type.getArgumentTypes(method.desc);
            var call = new InsnList();
            call.add(new VarInsnNode(Opcodes.ALOAD, 0));
            var slot = 1;
            for (var a = 0; a < args.length; a++) {
              call.add(new VarInsnNode(args[a].getOpcode(Opcodes.ILOAD), slot));
              slot += args[a].getSize();
            }
            var own = insn.desc.substring(1, insn.desc.indexOf(')'));
            var params = method.desc.substring(1, method.desc.indexOf(')'));
            call.add(
              new MethodInsnNode(
                Opcodes.INVOKESTATIC,
                GLOW,
                'cape',
                '(L' + PLAYER_MODEL + ';' + own + 'L' + CAPE_LAYER + ';' + params + ')V',
                false
              )
            );
            method.instructions.insertBefore(insn, call);
            method.instructions.remove(insn);
            method.maxStack = method.maxStack + slot;
          }
        }
        return node;
      },
    },
  };
}
