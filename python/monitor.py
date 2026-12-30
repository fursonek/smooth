"""Пять островков: системные показатели Windows, история, таймер и часы."""
import ctypes as ct
from collections import deque
import os
from time import monotonic, strftime
from smooth_plugin import Group, Island

app = Group()
kernel = ct.WinDLL("kernel32", use_last_error=True)
u64 = ct.c_ulonglong
gib = 1024 ** 3
history = deque(maxlen=60)
ram_history = deque(maxlen=60)
paused = False
previous = None
started = None
elapsed = 0


class Memory(ct.Structure):
    _fields_ = [("size", ct.c_uint32), ("percent", ct.c_uint32),
                ("total", u64), ("available", u64), ("rest", u64 * 5)]


@app.island("Нагрузка процессора", every=1)
def cpu(click):
    global previous, paused
    if click == "clear":
        history.clear()
    if click == "pause":
        paused = not paused
        previous = None
    if not paused:
        idle, system, user = u64(), u64(), u64()
        if not kernel.GetSystemTimes(ct.byref(idle), ct.byref(system), ct.byref(user)):
            raise ct.WinError(ct.get_last_error())
        total = system.value + user.value
        if previous and total > previous[0]:
            busy = 1 - (idle.value - previous[1]) / (total - previous[0])
            history.append(max(0, min(1, busy)))
        previous = total, idle.value
    last = history[-1] if history else 0
    label = f"{last:.0%}" if history else "…"
    result = Island("Пауза" if paused else f"CPU {label}", compact=label, ring=last)
    result.row("Использование процессора", f"{len(history)} из 60 замеров", chart=history)
    if history:
        avg = sum(history) / len(history)
        result.row(f"Среднее: {avg:.1%}", f"Пиковая нагрузка: {max(history):.1%}", chart=[avg])
    result.row("Продолжить" if paused else "Приостановить", "Сохранить историю", id="pause")
    result.row("Очистить историю", id="clear")
    return result


@app.island("Оперативная память", every=2)
def ram(click):
    info = Memory()
    info.size = ct.sizeof(info)
    if not kernel.GlobalMemoryStatusEx(ct.byref(info)):
        raise ct.WinError(ct.get_last_error())
    if click == "clear":
        ram_history.clear()
    used = info.total - info.available
    ratio = used / info.total
    ram_history.append(ratio)
    result = Island(f"RAM {ratio:.0%}", compact=f"{ratio:.0%}", ring=ratio)
    result.row(f"Занято {used/gib:.2f} из {info.total/gib:.2f} ГиБ",
               f"Доступно {info.available/gib:.2f} ГиБ", chart=[ratio])
    result.row("История использования", f"{len(ram_history)} из 60 замеров", chart=ram_history)
    result.row("Очистить историю", id="clear")
    return result


@app.island("Системный диск", every=60)
def disk(click):
    path = os.environ.get("SystemDrive", "C:") + "\\"
    available, total, free = u64(), u64(), u64()
    if not kernel.GetDiskFreeSpaceExW(path, ct.byref(available), ct.byref(total), ct.byref(free)):
        raise ct.WinError(ct.get_last_error())
    used = 1 - available.value / total.value
    result = Island(f"{available.value/gib:.0f} ГиБ", compact=f"{used:.0%}", icon="\uEDA2")
    result.row(f"{path}  Занято {used:.1%}", f"Доступно {available.value/gib:.1f} ГиБ", chart=[used])
    result.row("Обновить", "Последняя проверка: " + strftime("%H:%M:%S"), id="refresh")
    return result


@app.island("Секундомер", every=1)
def timer(click):
    global started, elapsed
    now = monotonic()
    if click == "toggle":
        if started is None:
            started = now
        else:
            elapsed += now - started
            started = None
    if click == "reset":
        elapsed, started = 0, None
    seconds = int(elapsed + (now - started if started is not None else 0))
    result = Island(f"{seconds // 60:02}:{seconds % 60:02}", icon="\uE916", ring=seconds % 60 / 60)
    result.row("Старт" if started is None else "Пауза", id="toggle")
    result.row("Сбросить", id="reset")
    return result


@app.island("Местное время", every=1)
def clock(click):
    result = Island(strftime("%H:%M:%S"), compact=strftime("%H:%M"))
    result.row("Сегодня", strftime("%d.%m.%Y"))
    result.row("Общий процесс Python", f"PID {os.getpid()}")
    return result


app.run()
