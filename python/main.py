"""Твой файл: меняй функции, добавляй свои перед app.run()."""
from time import strftime
from smooth_plugin import Group, Island

app = Group()
count = 0


@app.island("Часы", every=1)
def clock(click):
    return Island(strftime("%H:%M:%S"), compact=strftime("%H:%M"))


@app.island("Счётчик")
def counter(click):
    global count
    if click == "plus":
        count += 1
    elif click == "zero":
        count = 0
    item = Island(str(count), icon="★", ring=min(count / 10, 1))
    item.row("Добавить один", f"Сейчас: {count}", id="plus")
    item.row("Сбросить", id="zero")
    return item
@app.island('Мой остров')
def hello(click):
    return Island('Привет!')


app.run()
