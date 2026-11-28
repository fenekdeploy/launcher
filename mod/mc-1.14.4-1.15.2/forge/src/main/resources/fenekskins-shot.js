// [Copy] and [To a friend] after the screenshot line on Forge 1.14.2 to 1.16.4, which has no
// Mixin: the chat's addMessage passes each line through DoorHooks.shot first thing, and in the
// screen each Style.getClickEvent() goes through DoorHooks.clicked (a click on a word is the
// launcher's). Each rewrite only adds calls, never a branch. Methods are named by SRG name,
// which the game runs with. Both classes mark their rewrite in their static initializer, and
// the words come only with both marked.
var ASMAPI = Java.type('net.minecraftforge.coremod.api.ASMAPI');
var Opcodes = Java.type('org.objectweb.asm.Opcodes');
var InsnList = Java.type('org.objectweb.asm.tree.InsnList');
var InsnNode = Java.type('org.objectweb.asm.tree.InsnNode');
var LdcInsnNode = Java.type('org.objectweb.asm.tree.LdcInsnNode');
var MethodInsnNode = Java.type('org.objectweb.asm.tree.MethodInsnNode');
var MethodNode = Java.type('org.objectweb.asm.tree.MethodNode');
var VarInsnNode = Java.type('org.objectweb.asm.tree.VarInsnNode');

var DOOR = 'to/fenek/skins/forge/DoorHooks';
var TEXT = 'Lnet/minecraft/util/text/ITextComponent;';
var CLICK = 'Lnet/minecraft/util/text/event/ClickEvent;';
var OBJECT = 'Ljava/lang/Object;';

// DoorHooks.shotHook(kind) first thing in the class's static initializer, made if it has none.
function mark(node, kind) {
  var init = null;
  for (var m = 0; m < node.methods.size(); m++) {
    if (node.methods.get(m).name === '<clinit>') {
      init = node.methods.get(m);
    }
  }
  if (init === null) {
    init = new MethodNode(Opcodes.ACC_STATIC, '<clinit>', '()V', null, null);
    init.instructions.add(new InsnNode(Opcodes.RETURN));
    node.methods.add(init);
  }
  var call = new InsnList();
  call.add(new LdcInsnNode(kind));
  call.add(
    new MethodInsnNode(Opcodes.INVOKESTATIC, DOOR, 'shotHook', '(Ljava/lang/String;)V', false)
  );
  init.instructions.insert(call);
  init.maxStack = Math.max(init.maxStack, 1);
}

function initializeCoreMod() {
  return {
    fenekskins_shot_chat: {
      target: { type: 'CLASS', name: 'net.minecraft.client.gui.NewChatGui' },
      transformer: function (node) {
        // printChatMessage(ITextComponent)
        var name = ASMAPI.mapMethod('func_146227_a');
        for (var m = 0; m < node.methods.size(); m++) {
          var target = node.methods.get(m);
          if (target.name === name && target.desc === '(' + TEXT + ')V') {
            var call = new InsnList();
            call.add(new VarInsnNode(Opcodes.ALOAD, 1));
            call.add(new VarInsnNode(Opcodes.ALOAD, 0));
            call.add(
              new MethodInsnNode(
                Opcodes.INVOKESTATIC,
                DOOR,
                'shot',
                '(' + TEXT + OBJECT + ')' + TEXT,
                false
              )
            );
            call.add(new VarInsnNode(Opcodes.ASTORE, 1));
            target.instructions.insert(call);
            target.maxStack = Math.max(target.maxStack, 2);
            mark(node, 'chat');
            break;
          }
        }
        return node;
      },
    },
    fenekskins_shot_click: {
      target: { type: 'CLASS', name: 'net.minecraft.client.gui.screen.Screen' },
      transformer: function (node) {
        // Style.getClickEvent
        var name = ASMAPI.mapMethod('func_150235_h');
        var count = 0;
        for (var m = 0; m < node.methods.size(); m++) {
          var target = node.methods.get(m);
          if ((target.access & Opcodes.ACC_STATIC) !== 0) {
            continue;
          }
          var insns = target.instructions.toArray();
          var here = false;
          for (var i = 0; i < insns.length; i++) {
            var insn = insns[i];
            if (
              insn.getOpcode() === Opcodes.INVOKEVIRTUAL &&
              insn.owner === 'net/minecraft/util/text/Style' &&
              insn.name === name &&
              insn.desc === '()' + CLICK
            ) {
              var call = new InsnList();
              call.add(new VarInsnNode(Opcodes.ALOAD, 0));
              call.add(
                new MethodInsnNode(
                  Opcodes.INVOKESTATIC,
                  DOOR,
                  'clicked',
                  '(' + CLICK + OBJECT + ')' + CLICK,
                  false
                )
              );
              target.instructions.insert(insn, call);
              here = true;
              count++;
            }
          }
          if (here) {
            target.maxStack += 1;
          }
        }
        if (count > 0) {
          mark(node, 'click');
        }
        return node;
      },
    },
  };
}
