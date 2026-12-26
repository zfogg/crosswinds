@echo off
set "BASH_EXE="
if exist "%~dp0.sqlc-env" (
  for /f "usebackq tokens=1,* delims==" %%A in ("%~dp0.sqlc-env") do (
    if "%%A"=="BASH_EXE" set "BASH_EXE=%%B"
  )
)
if not defined BASH_EXE (
  for /f "delims=" %%I in ('where bash 2^>nul') do (
    set "BASH_EXE=%%I"
    goto :found_bash
  )
)
if not defined BASH_EXE (
  echo Error: bash is required to run the sqlc Rust plugin wrapper. 1>&2
  echo Install Git Bash: https://git-scm.com/downloads/win 1>&2
  exit /b 1
)
:found_bash
"%BASH_EXE%" "%~dp0sqlc-gen-rust" %*
