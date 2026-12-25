import json, os, sys, time
from jeepney import DBusAddress, HeaderFields, MatchRule, MessageType, message_bus, new_error, new_method_call, new_method_return, new_signal
from jeepney.io.blocking import open_dbus_connection

OUT = open(sys.argv[1], 'a', buffering=1)
NAME = 'org.kde.StatusNotifierWatcher'
ITEM = 'org.kde.StatusNotifierItem'
PROPERTIES = 'org.freedesktop.DBus.Properties'
bus = open_dbus_connection(bus='SESSION')
items, waiting = [], {}


def look(owner, path, why):
    ask = new_method_call(DBusAddress(path, bus_name=owner, interface=PROPERTIES), 'GetAll', 's', (ITEM,))
    serial = next(bus.outgoing_serial)
    waiting[serial] = why
    bus.send(ask, serial=serial)


def answer(message):
    fields = message.header.fields
    method, sender = fields.get(HeaderFields.member), fields.get(HeaderFields.sender)
    values = {'RegisteredStatusNotifierItems': ('as', items), 'IsStatusNotifierHostRegistered': ('b', True), 'ProtocolVersion': ('i', 0)}
    if method == 'RegisterStatusNotifierItem':
        path = message.body[0] if message.body[0].startswith('/') else '/StatusNotifierItem'
        items.append(sender + path)
        bus.send(new_method_return(message))
        bus.send(message_bus.AddMatch(MatchRule(type='signal', sender=sender, interface=ITEM)))
        look(sender, path, 'registered')
        bus.send(new_signal(DBusAddress('/StatusNotifierWatcher', interface=NAME), 'StatusNotifierItemRegistered', 's', (items[-1],)))
    elif method == 'Get':
        bus.send(new_method_return(message, 'v', (values[message.body[1]],)))
    elif method == 'GetAll':
        bus.send(new_method_return(message, 'a{sv}', (values,)))
    elif method == 'RegisterStatusNotifierHost':
        bus.send(new_method_return(message))
    else:
        bus.send(new_error(message, 'org.freedesktop.DBus.Error.UnknownMethod'))


bus.send_and_get_reply(message_bus.RequestName(NAME))
OUT.write('{"why": "tray ready"}\n')
while True:
    message = bus.receive()
    kind, fields = message.header.message_type, message.header.fields
    if kind == MessageType.method_call:
        answer(message)
    elif kind == MessageType.signal and fields.get(HeaderFields.interface) == ITEM:
        look(fields[HeaderFields.sender], fields[HeaderFields.path], fields[HeaderFields.member])
    elif kind == MessageType.method_return and fields.get(HeaderFields.reply_serial) in waiting:
        values = {k: v[1] for k, v in message.body[0].items()}
        name, folder = values.get('IconName', ''), values.get('IconThemePath', '')
        file = name if name.startswith('/') else os.path.join(folder, name + '.png')
        why = waiting.pop(fields[HeaderFields.reply_serial])
        OUT.write(json.dumps({'at': time.time(), 'why': why, 'name': name, 'folder': folder, 'there': os.path.isfile(file), 'status': values.get('Status')}) + '\n')
